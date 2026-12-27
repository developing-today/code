// Run with Node after web/build.sh. An independent JavaScript model of the
// same rules is the oracle: scripted and random pilots must match the
// WebAssembly build on every tick, and snapshots must match byte for byte.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the last outcome; the body is the app state.
const snapshotBody = (text) => text.split("\n#outcome ")[0];

const DIRS = { n: [0, -1], ne: [1, -1], e: [1, 0], se: [1, 1], s: [0, 1], sw: [-1, 1], w: [-1, 0], nw: [-1, -1], stop: [0, 0] };
const DIAG = [[1, 1], [-1, 1], [-1, -1], [1, -1]];
const DOORS = [[9, 1], [18, 5], [9, 10], [1, 5]];
const WAVES = [[6, 0, 0, 1], [8, 2, 0, 2], [8, 3, 1, 2], [10, 4, 1, 3], [12, 4, 2, 3]];
const VALUE = { c: 50, s: 100, S: 250 };
const sign = (a) => (a > 0 ? 1 : a < 0 ? -1 : 0);
function sample(m, range) {
  for (;;) {
    m.rng = (m.rng * 48271) % 2147483647;
    const raw = m.rng - 1;
    if (raw < 2147483646 - (2147483646 % range)) return raw % range;
  }
}
function place(m, taken) {
  for (;;) {
    const x = 1 + sample(m, 18);
    const y = 1 + sample(m, 10);
    const far = Math.max(Math.abs(x - m.px), Math.abs(y - m.py)) >= 4;
    const door = DOORS.some(([dx, dy]) => dx === x && dy === y);
    const used = taken.some(([tx, ty]) => tx === x && ty === y);
    if (far && !door && !used) return [x, y];
  }
}
function setup(m) {
  const [c, s, p, h] = WAVES[m.wave - 1];
  const taken = [];
  m.hostages = [];
  for (let i = 0; i < h; i++) { const pos = place(m, taken); taken.push(pos); m.hostages.push(pos); }
  for (let i = 0; i < p; i++) { const pos = place(m, taken); taken.push(pos); m.enemies.push({ k: "S", x: pos[0], y: pos[1], dx: 0, dy: 0, hp: 3 }); }
  m.queue = [];
  let cl = c, sl = s;
  for (let i = 0; i < c + s; i++) {
    if (sl > 0 && (i % 3 === 2 || cl === 0)) { m.queue.push("s"); sl--; } else { m.queue.push("c"); cl--; }
  }
  m.phase = "playing";
}
function init(seed) {
  const m = { seed, rng: (seed % 2147483646) + 1, t: 0, px: 9, py: 5, md: "stop", fd: "stop", cd: 0,
    bullets: Array.from({ length: 6 }, () => ({ on: false, x: 0, y: 0, dx: 0, dy: 0 })),
    enemies: [], queue: [], hostages: [], wave: 1, phase: "playing", pause: 0, score: 0, mult: 1, lives: 5,
    inv: 0, kills: 0, rescued: 0, lost: 0, log: [], outcome: "" };
  setup(m);
  return m;
}
const inside = (x, y) => x >= 1 && x <= 18 && y >= 1 && y <= 10;
function hit(m, b) {
  const e = m.enemies.find((e) => e.hp > 0 && e.x === b.x && e.y === b.y);
  if (!e) return;
  b.on = false;
  e.hp--;
  if (e.hp === 0) { m.score += VALUE[e.k] * m.mult; m.kills++; }
}
function tick(m) {
  if (m.phase === "won" || m.phase === "over") return;
  m.t++;
  if (m.phase === "intermission") {
    m.pause--;
    if (m.pause === 0) { m.wave++; setup(m); }
  }
  const [mx, my] = DIRS[m.md];
  if (inside(m.px + mx, m.py)) m.px += mx;
  if (inside(m.px, m.py + my)) m.py += my;
  const before = m.hostages.length;
  const found = m.hostages.filter(([x, y]) => x === m.px && y === m.py).length;
  m.hostages = m.hostages.filter(([x, y]) => !(x === m.px && y === m.py));
  for (let i = 0; i < found; i++) { m.score += 500 * m.mult; m.mult = Math.min(m.mult + 1, 5); m.rescued++; }
  void before;
  if (m.inv > 0) m.inv--;
  if (m.cd > 0) m.cd--;
  else if (m.fd !== "stop") {
    const slot = m.bullets.find((b) => !b.on);
    if (slot) { const [dx, dy] = DIRS[m.fd]; Object.assign(slot, { on: true, x: m.px, y: m.py, dx, dy }); m.cd = 2; }
  }
  for (const b of m.bullets) {
    for (let k = 0; k < 2 && b.on; k++) {
      b.x += b.dx; b.y += b.dy;
      if (!inside(b.x, b.y)) b.on = false; else hit(m, b);
    }
  }
  if (m.phase === "playing") {
    const alive = m.enemies.filter((e) => e.hp > 0).length;
    const born = [];
    for (const e of m.enemies) {
      if (e.hp === 0) continue;
      if (e.k === "c" && m.t % 3 === 0) { e.x += sign(m.px - e.x); e.y += sign(m.py - e.y); }
      if (e.k === "s" && m.t % 2 === 0) {
        if (!inside(e.x + e.dx, 1)) e.dx = -e.dx;
        if (!inside(1, e.y + e.dy)) e.dy = -e.dy;
        e.x += e.dx; e.y += e.dy;
      }
      // A spawner counts its births in dx and stops at twelve, so it must be killed to clear the wave.
      if (e.k === "S" && m.t % 30 === 0 && e.dx < 12 && alive + born.length < 20) { born.push({ k: "c", x: e.x, y: e.y, dx: 0, dy: 0, hp: 1 }); e.dx++; }
    }
    m.enemies.push(...born);
    if (m.queue.length > 0 && m.t % 4 === 0) {
      const k = m.queue.shift();
      const [x, y] = DOORS[sample(m, 4)];
      const [dx, dy] = k === "s" ? DIAG[sample(m, 4)] : [0, 0];
      m.enemies.push({ k, x, y, dx, dy, hp: k === "s" ? 2 : 1 });
    }
  }
  for (const b of m.bullets) if (b.on) hit(m, b);
  m.hostages = m.hostages.filter(([x, y]) => {
    const taken = m.enemies.some((e) => e.hp > 0 && e.k !== "S" && e.x === x && e.y === y);
    if (taken) m.lost++;
    return !taken;
  });
  if (m.inv === 0 && m.enemies.some((e) => e.hp > 0 && e.x === m.px && e.y === m.py)) {
    m.lives--; m.mult = 1; m.px = 9; m.py = 5; m.inv = 20; m.cd = 0;
    // Chasers and spinners fall back through the doors; spawners stay.
    const back = m.enemies.filter((e) => e.hp > 0 && e.k !== "S").map((e) => e.k);
    m.queue = [...back, ...m.queue];
    m.enemies = m.enemies.filter((e) => e.k === "S");
    for (const b of m.bullets) b.on = false;
    if (m.lives === 0) m.phase = "over";
  }
  m.enemies = m.enemies.filter((e) => e.hp > 0);
  if (m.phase === "playing" && m.queue.length === 0 && m.enemies.length === 0) {
    m.score += 1000 * m.wave;
    if (m.wave === 5) m.phase = "won"; else { m.phase = "intermission"; m.pause = 10; }
  }
}
function command(m, kind, dir) {
  if (m.phase === "won" || m.phase === "over") return false;
  const key = kind === "m" ? "md" : "fd";
  if (m[key] !== dir) { m[key] = dir; m.log.push(`${m.t}:${kind}:${dir}`); }
  return true;
}
const snapshot = (m) => `twinstick-arena v1 ${m.seed} ${m.t} ${m.log.length ? m.log.join(",") : "-"}`;
function records(m) {
  return { tick: m.t, wave: m.wave, phase: m.phase, score: m.score, multiplier: m.mult, lives: m.lives,
    enemies: m.enemies.length, queued: m.queue.length, hostages: m.hostages.length, rescued: m.rescued,
    lost: m.lost, kills: m.kills, hints: 0, hint_debt: 0, bullets: m.bullets.filter((b) => b.on).length, player: { x: m.px, y: m.py } };
}
// The scripted pilot used by the Roc goldens: circle the arena in
// 20-tick legs and aim at the first enemy in spawn order.
const LEGS = ["e", "s", "w", "n", "ne", "sw", "se", "nw"];
function pilot(m) {
  const leg = LEGS[Math.floor(m.t / 20) % 8];
  command(m, "m", leg);
  const e = m.enemies[0];
  let aim = "stop";
  if (e) { const dx = sign(e.x - m.px), dy = sign(e.y - m.py); aim = Object.keys(DIRS).find((k) => DIRS[k][0] === dx && DIRS[k][1] === dy && k !== "stop") ?? "stop"; }
  command(m, "f", aim);
}

// A pilot that backs away from the nearest enemy while shooting at it.
function dodger(m) {
  let near = null, best = 1e9;
  for (const e of m.enemies) { const d = Math.max(Math.abs(e.x - m.px), Math.abs(e.y - m.py)); if (d < best) { best = d; near = e; } }
  const name = (dx, dy) => Object.keys(DIRS).find((k) => DIRS[k][0] === dx && DIRS[k][1] === dy) ?? "stop";
  if (!near) { const h = m.hostages[0]; command(m, "m", h ? name(sign(h[0] - m.px), sign(h[1] - m.py)) : "stop"); command(m, "f", "stop"); return; }
  const spawner = m.enemies.find((e) => e.k === "S");
  const target = spawner && best > 4 ? spawner : near;
  const ax = sign(target.x - m.px), ay = sign(target.y - m.py);
  command(m, "f", name(ax, ay));
  if (best <= 3) {
    let dx = -ax, dy = -ay;
    if (!inside(m.px + dx, m.py)) dx = 0;
    if (!inside(m.px, m.py + dy)) dy = 0;
    if (dx === 0 && dy === 0) { dx = m.px < 9 ? 1 : -1; dy = m.py < 5 ? 1 : -1; }
    ({ ax: dx, ay: dy } = { ax: dx, ay: dy });
    command(m, "m", name(dx, dy));
  } else {
    const h = m.hostages[0];
    const goal = h ?? (target.k === "S" && best > 4 && Math.max(Math.abs(target.x - m.px), Math.abs(target.y - m.py)) > 3 ? [target.x, target.y] : null);
    command(m, "m", goal ? name(sign(goal[0] - m.px), sign(goal[1] - m.py)) : "stop");
  }
}

const file = new URL("./web/twinstick-arena-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file), 0n);

const done = (m) => m.phase === "won" || m.phase === "over";
// Mirror every command the model accepts into the app.
function steerBoth(m, kind, dir) {
  const before = m.log.length;
  command(m, kind, dir);
  if (m.log.length > before) app.update(1, `${kind === "m" ? "move" : "fire"} ${dir}`);
}
const names = Object.keys(DIRS);
let checked = 0;
for (const seed of [0, 1, 7, 42, 2026]) {
  for (const style of ["pilot", "dodger", "random"]) {
    app.reset(BigInt(seed));
    const m = init(seed);
    let script = seed * 31 + style.length;
    const rand = (n) => {
      script = (script * 1103515245 + 12345) % 2147483648;
      return script % n;
    };
    let restored = false;
    while (!done(m) && m.t < 1500) {
      const shadow = { ...m, log: [...m.log] };
      if (style === "pilot") pilot(shadow);
      else if (style === "dodger") dodger(shadow);
      else {
        if (rand(6) === 0) shadow.md = names[rand(9)];
        if (rand(6) === 0) shadow.fd = names[rand(9)];
      }
      steerBoth(m, "m", shadow.md);
      steerBoth(m, "f", shadow.fd);
      if (m.t % 2 === 0) app.update(0, JSON.stringify({ v: 1, cap: "time.tick" }));
      else app.update(1, "tick");
      tick(m);
      const r = app.records();
      const where = `seed ${seed} ${style} tick ${m.t}`;
      const { outcome, app_result, waves, ...rest } = r;
      assert.deepEqual(rest, records(m), where);
      assert.equal(app_result.score, m.score, where);
      assert.equal(snapshotBody(app.snapshot()), snapshot(m), where);
      if (!restored && m.t >= 300) {
        restored = true;
        const snap = app.snapshot();
        app.reset(9n);
        app.restore(snap);
        assert.deepEqual((({ outcome, ...x }) => x)(app.records()), (({ outcome, ...x }) => x)(r), where);
      }
      checked++;
    }
    if (done(m)) {
      assert.match(app.view(), m.phase === "won" ? /YOU WIN - all 5 waves cleared/ : /GAME OVER on wave \d/);
      assert.deepEqual(app.wants().subscribe, []);
    }
  }
}
console.log("Verified", checked, "ticks of scripted and random play against the JavaScript model");
