// Usage: node pkgs/id/apps/cube-drills/test-web.mjs after building the web target.
// Oracle: the browser WASM records show each position's checkers but not its
// equities until it is answered. This test recomputes the exact money-play
// cubeful equities of every position with its own full search over rolls,
// moves and cube states, answers from those numbers by click, and checks
// the revealed equities, the scoring, snapshot round trips and the results.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/cube-drills-web.wasm", import.meta.url),
);

const rolls = [];
for (let a = 1; a <= 6; a++)
  for (let b = a; b <= 6; b++) rolls.push([a, b, a === b ? 1 : 2]);

// Positions are arrays of checker counts on points 1 to 6.
function playDie(pos, d) {
  const out = new Map();
  const add = (next) => out.set(next.join(","), next);
  if (pos.every((n) => n === 0)) return [pos];
  for (let p = d + 1; p <= 6; p++)
    if (pos[p - 1]) {
      const n = pos.slice();
      n[p - 1]--;
      n[p - d - 1]++;
      add(n);
    }
  if (pos[d - 1]) {
    const n = pos.slice();
    n[d - 1]--;
    add(n);
  }
  let above = false;
  for (let p = d; p <= 6; p++) if (pos[p - 1]) above = true;
  if (!above)
    for (let p = d - 1; p >= 1; p--)
      if (pos[p - 1]) {
        const n = pos.slice();
        n[p - 1]--;
        add(n);
        break;
      }
  return [...out.values()];
}

const moveMemo = new Map();
function moves(pos, a, b) {
  const key = `${pos}|${a}|${b}`;
  if (moveMemo.has(key)) return moveMemo.get(key);
  const out = new Map();
  const seqs =
    a === b
      ? [[a, a, a, a]]
      : [
          [a, b],
          [b, a],
        ];
  for (const seq of seqs) {
    let cur = [pos];
    for (const d of seq) cur = cur.flatMap((p) => playDie(p, d));
    for (const p of cur) out.set(p.join(","), p);
  }
  const list = [...out.values()];
  moveMemo.set(key, list);
  return list;
}

// Cube state from the roller's view: C centered, O roller owns, X opponent owns.
const flip = { C: "C", O: "X", X: "O" };
const ndMemo = new Map();
const vMemo = new Map();
function nd(a, b, s) {
  const key = `${a}|${b}|${s}`;
  if (ndMemo.has(key)) return ndMemo.get(key);
  let total = 0;
  for (const [d1, d2, w] of rolls) {
    let best = -Infinity;
    for (const a2 of moves(a, d1, d2)) {
      const v = a2.every((n) => n === 0) ? 1 : -value(b, a2, flip[s]);
      if (v > best) best = v;
    }
    total += w * best;
  }
  const result = total / 36;
  ndMemo.set(key, result);
  return result;
}
function value(a, b, s) {
  const key = `${a}|${b}|${s}`;
  if (vMemo.has(key)) return vMemo.get(key);
  const n = nd(a, b, s);
  const v = s === "X" ? n : Math.max(n, Math.min(2 * nd(a, b, "X"), 1));
  vMemo.set(key, v);
  return v;
}
function decide(me, opp) {
  const n = nd(me, opp, "C");
  const dt = 2 * nd(me, opp, "X");
  const best = dt > 1 ? (n < 1 ? "dp" : "nd") : dt > n ? "dt" : "nd";
  return { nd: Math.round(n * 1000), dt: Math.round(dt * 1000), best };
}

const click = (x, y = 0, button = "primary") =>
  JSON.stringify({
    type: "pointer",
    event: "release",
    button,
    is_click: true,
    x,
    y,
  });
const column = { nd: 0, dt: 1, dp: 2 };
const wrong = { nd: "dt", dt: "dp", dp: "nd" };

const seen = new Set();
let drills = 0;
for (const seed of [0n, 1n, 2n, 3n, 4n, 5n, 6n, 7n]) {
  const game = await WebWasmApp.instantiate(bytes, seed);
  const twin = await WebWasmApp.instantiate(bytes, seed);
  assert.deepEqual(
    game.records(),
    twin.records(),
    "same seed must deal the same drill",
  );
  assert.ok(
    game.view().includes("Buttons: [nd] [dt] [dp] [hint] [quit]"),
    "verbatim state-aware Buttons row at the start",
  );
  for (const bad of [
    "double",
    "nd junk",
    "new x",
    "restart",
    "undo",
    "next",
    click(9),
    click(0, 1),
    click(0, 0, "secondary"),
  ]) {
    const before = game.records();
    game.update(1, bad);
    assert.deepEqual(game.records(), before, `refused move changed play: ${bad}`);
    assert.ok(game.view().includes("Notice:"), `refusal shows a notice: ${bad}`);
  }
  // Even seeds answer everything right; odd seeds miss the fourth answer,
  // and seed 7 misses every answer.
  for (let k = 0; k < 10; k++) {
    const rec = game.records();
    const cur = rec.current;
    assert.equal(cur.number, k + 1);
    for (const hidden of ["nd", "dt", "best", "answer"])
      assert.ok(!(hidden in cur), `the current position hides ${hidden}`);
    seen.add(`${cur.me}|${cur.opp}`);
    const truth = decide(cur.me, cur.opp);
    const miss = seed === 7n || (seed % 2n === 1n && k === 3);
    const pick = miss ? wrong[truth.best] : truth.best;
    game.update(1, click(column[pick]));
    const after = game.records();
    const last = after.answered[k];
    assert.deepEqual([last.me, last.opp], [cur.me, cur.opp]);
    assert.equal(last.best, truth.best, `seed ${seed} position ${k + 1}`);
    assert.ok(Math.abs(last.nd - truth.nd) <= 1, `nd ${last.nd} ${truth.nd}`);
    assert.ok(Math.abs(last.dt - truth.dt) <= 1, `dt ${last.dt} ${truth.dt}`);
    assert.equal(last.right, !miss);
    if (k % 3 === 0 || k === 9) {
      const saved = game.snapshot();
      const resumed = await WebWasmApp.instantiate(bytes, 0n);
      resumed.restore(saved);
      assert.equal(resumed.snapshot(), saved);
      assert.deepEqual(resumed.records(), game.records());
      assert.equal(resumed.view(), game.view());
    }
  }
  const done = game.records();
  assert.equal(done.finished, true);
  assert.equal(done.current, null);
  const expected = seed === 7n ? 0 : seed % 2n === 1n ? 9 : 10;
  assert.equal(done.score, expected);
  assert.equal(done.app_result.outcome, expected >= 8 ? "won" : "lost");
  if (seed % 2n === 1n && seed !== 7n) assert.equal(done.best_streak, 6);
  assert.equal(done.grade, seed === 7n ? "F" : seed % 2n === 1n ? "A" : "S");
  assert.equal(done.debt, 0);
  assert.ok(game.view().includes("Buttons: [next] [restart]"));
  const final = game.records();
  game.update(1, "nd");
  assert.deepEqual(game.records(), final, "answers after the drill are refused");
  assert.ok(game.view().includes("Notice: drill over"));
  // Button-only progression: click [next]; a pass escalates to level 2,
  // a loss (seed 7) eases back and holds at level 1.
  game.update(1, click(0));
  const escalated = game.records();
  assert.equal(escalated.level, expected >= 8 ? 2 : 1);
  assert.equal(escalated.length, expected >= 8 ? 12 : 10);
  assert.equal(escalated.pass_mark, expected >= 8 ? 10 : 8);
  assert.equal(escalated.finished, false);
  assert.equal(escalated.score, 0);
  drills += 1;
}
console.log(
  `Cube Drills web WASM: ${drills} drills matched independently computed cube equities on ${seen.size} positions`,
);
