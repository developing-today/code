// Usage: node pkgs/id/apps/mahjong-solitaire/test-web.mjs after building the web target.
// Oracle: the browser WASM records expose the tiles on the layout, whether
// each is free, and a face only for uncovered tiles. This test rebuilds the
// Turtle layout and its blocking rules independently, ports the seeded
// deal to recover the removal order, checks every face the records show
// against the port and that covered faces stay hidden, then clears the
// layout by clicking the tiles of each pair, with snapshot round trips,
// illegal-move rejection, undo and the win.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// The snapshot keeps the notice line so a restored world publishes the same
// records (#32066); a refused command may change only that line.
const withoutStatus = (text) => {
  const doc = JSON.parse(text);
  delete doc.notice;
  return JSON.stringify(doc);
};

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/mahjong-solitaire-web.wasm", import.meta.url));

const MASK = (1n << 64n) - 1n;
const rng = s => {
  const x = s === 0n ? 88172645463325252n : s;
  const a = x ^ ((x << 13n) & MASK);
  const b = a ^ (a >> 7n);
  return b ^ ((b << 17n) & MASK);
};
const shuffle = (items, state) => {
  const out = items.slice();
  for (let i = out.length - 1; i > 0; i--) {
    state = rng(state);
    const j = Number(state % BigInt(i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return { items: out, state };
};

// The Turtle: 87 + 36 + 16 + 4 + 1 tiles in half-tile units.
const pos = [];
for (const [y, a, b] of [[0, 2, 24], [2, 6, 20], [4, 4, 22], [6, 2, 24], [8, 2, 24], [10, 4, 22], [12, 6, 20], [14, 2, 24]]) {
  for (let x = a; x <= b; x += 2) pos.push([x, y, 0]);
}
pos.push([0, 7, 0], [26, 7, 0], [28, 7, 0]);
for (const [z, a, b] of [[1, 8, 18], [2, 10, 16], [3, 12, 14]]) {
  for (let y = a - 6; y <= b - 6; y += 2) for (let x = a; x <= b; x += 2) pos.push([x, y, z]);
}
pos.push([13, 7, 4]);
pos.sort((p, q) => p[2] - q[2] || p[1] - q[1] || p[0] - q[0]);
assert.equal(pos.length, 144);
const near = (a, b) => Math.abs(a - b) < 2;
const above = pos.map(p => pos.flatMap((q, j) => (q[2] === p[2] + 1 && near(q[0], p[0]) && near(q[1], p[1]) ? [j] : [])));
const leftOf = pos.map(p => pos.flatMap((q, j) => (q[2] === p[2] && q[0] === p[0] - 2 && near(q[1], p[1]) ? [j] : [])));
const rightOf = pos.map(p => pos.flatMap((q, j) => (q[2] === p[2] && q[0] === p[0] + 2 && near(q[1], p[1]) ? [j] : [])));
const free = (present, i) => present[i] && above[i].every(j => !present[j]) && (leftOf[i].every(j => !present[j]) || rightOf[i].every(j => !present[j]));

const CODES = [
  ..."123456789".split("").map(d => `p${d}`),
  ..."123456789".split("").map(d => `s${d}`),
  ..."123456789".split("").map(d => `m${d}`),
  "We", "Ws", "Ww", "Wn", "Dr", "Dg", "Dw", "F1", "F2", "F3", "F4", "S1", "S2", "S3", "S4",
];
const facePairs = [...Array.from({ length: 68 }, (_, k) => [k >> 1, k >> 1]), [34, 35], [36, 37], [38, 39], [40, 41]];

function port(seed) {
  let state = rng(seed ^ 11400714819323198485n);
  for (let attempt = 0; attempt < 40; attempt++) {
    const present = new Array(144).fill(true);
    const plan = [];
    let ok = true;
    for (let k = 0; k < 72; k++) {
      const fr = present.flatMap((_, i) => (free(present, i) ? [i] : []));
      if (fr.length < 2) { ok = false; break; }
      state = rng(state);
      const i = fr[Number(state % BigInt(fr.length))];
      const rest = fr.filter(j => j !== i);
      state = rng(state);
      const j = rest[Number(state % BigInt(rest.length))];
      present[i] = present[j] = false;
      plan.push([i, j]);
    }
    if (!ok) continue;
    const idx = shuffle([...Array(72).keys()], state);
    const faces = new Array(144);
    plan.forEach(([i, j], k) => { const [a, b] = facePairs[idx.items[k]]; faces[i] = a; faces[j] = b; });
    return { faces, plan };
  }
  throw new Error("no deal");
}

// A click lands on the topmost tile covering the half-cell; the top-left
// cell of a tile can be covered from above, so click a cell only this tile
// shows: any of its four cells not covered by a tile still on the layout.
const clickCell = (present, i) => {
  const [x, y, z] = pos[i];
  for (const [cx, cy] of [[x, y], [x + 1, y], [x, y + 1], [x + 1, y + 1]]) {
    const top = pos.reduce((best, q, j) => (present[j] && cx >= q[0] && cx <= q[0] + 1 && cy >= q[1] && cy <= q[1] + 1 && (best < 0 || q[2] > pos[best][2]) ? j : best), -1);
    if (top === i) return JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x: cx, y: cy });
  }
  throw new Error(`tile ${i + 1} has no visible cell`);
};

let played = 0;
for (const seed of [0n, 1n, 2n, 3n]) {
  const game = await WebWasmApp.instantiate(bytes, seed);
  const twin = await WebWasmApp.instantiate(bytes, seed);
  const initial = game.records();
  assert.deepEqual(initial, twin.records(), "same seed must produce the same deal");
  assert.equal(initial.app_id, "mahjong-solitaire");
  assert.equal(initial.left, 144);
  assert.equal(initial.tiles.length, 144);
  const { faces, plan } = port(seed);
  const present = new Array(144).fill(true);
  let hidden = 0;
  for (const t of initial.tiles) {
    const i = t.id - 1;
    assert.deepEqual([t.x, t.y, t.z], pos[i]);
    assert.equal(t.free, free(present, i));
    const covered = above[i].some(j => present[j]);
    if (covered) { assert.equal(t.face, "??"); hidden += 1; } else assert.equal(t.face, CODES[faces[i]]);
  }
  assert.equal(hidden, 60);
  assert.ok(!JSON.stringify(initial).includes("solution") && !game.snapshot().includes('"p1"'));
  assert.ok(game.view().includes("GOAL: clear all 144 tiles") && game.view().includes("DANGER:"));
  assert.ok(game.view().includes("Buttons: [hint] [resign] [help]"));

  const blocked = present.findIndex((_, i) => !free(present, i));
  for (const bad of [`select ${blocked + 1}`, "select 145", "match 1 1", "undo", "shuffle", "deselect", "nonsense", JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x: 0, y: 0 })]) {
    const before = game.snapshot();
    game.update(1, bad);
    assert.equal(withoutStatus(game.snapshot()), withoutStatus(before), `illegal move changed state: ${bad}`);
  }

  // A button label works typed exactly; the hint selects a free tile.
  game.update(1, "[hint]");
  assert.notEqual(game.records().selected, 0);
  assert.equal(game.records().hints, 1);
  game.update(1, "deselect");
  assert.equal(game.records().selected, 0);

  // Remove the first pair by text, undo it, then clear everything by clicks.
  game.update(1, `match ${plan[0][0] + 1} ${plan[0][1] + 1}`);
  assert.equal(game.records().left, 142);
  game.update(1, "undo");
  assert.equal(game.records().left, 144);

  for (const [k, [i, j]] of plan.entries()) {
    assert.equal(game.records().won, false);
    game.update(1, clickCell(present, i));
    assert.equal(game.records().selected, i + 1);
    game.update(1, clickCell(present, j));
    present[i] = present[j] = false;
    const rec = game.records();
    assert.equal(rec.left, 142 - 2 * k);
    assert.equal(rec.selected, 0);
    for (const t of rec.tiles) {
      const covered = above[t.id - 1].some(q => present[q]);
      assert.equal(t.face, covered ? "??" : CODES[faces[t.id - 1]]);
    }
    if (k % 12 === 0 || k === plan.length - 1) {
      const saved = game.snapshot();
      const resumed = await WebWasmApp.instantiate(bytes, 0n);
      resumed.restore(saved);
      assert.equal(resumed.snapshot(), saved);
      assert.deepEqual(resumed.records(), game.records());
      assert.equal(resumed.view(), game.view());
    }
  }
  const done = game.records();
  assert.equal(done.won, true, `seed ${seed}: clearing the layout should win`);
  assert.equal(done.left, 0);
  assert.equal(done.app_result.outcome, "won");
  assert.ok(game.view().includes("CLEARED"));
  assert.ok(game.view().includes("Buttons: [next] [reset] [help]"));
  const after = game.snapshot();
  game.update(1, "undo");
  assert.equal(withoutStatus(game.snapshot()), withoutStatus(after), "moves after the win are rejected");
  played += 1;
}
console.log(`Mahjong Solitaire web WASM cleared ${played} seeded Turtle deals, with covered faces hidden throughout`);
