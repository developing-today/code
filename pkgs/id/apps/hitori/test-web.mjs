// Usage: node pkgs/id/apps/hitori/test-web.mjs after building the web target.
// Oracle: the browser WASM records expose only the digits and the player's
// marks. This test finds a shading from the digits alone with an
// independent backtracking solver, plays it with pointer clicks, and checks
// rule highlights, snapshot round trips, illegal-move rejection and the win.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/hitori-web.wasm", import.meta.url));

const neighbours = (n, i) => {
  const r = Math.floor(i / n), c = i % n, out = [];
  if (r > 0) out.push(i - n);
  if (r + 1 < n) out.push(i + n);
  if (c > 0) out.push(i - 1);
  if (c + 1 < n) out.push(i + 1);
  return out;
};
const sameLine = (n, i, j) => Math.floor(i / n) === Math.floor(j / n) || i % n === j % n;
function connected(n, dark) {
  const start = dark.findIndex(d => !d);
  const seen = new Set([start]);
  const stack = [start];
  while (stack.length) for (const j of neighbours(n, stack.pop())) if (!dark[j] && !seen.has(j)) { seen.add(j); stack.push(j); }
  return dark.every((d, i) => d || seen.has(i));
}

// Only cells whose digit repeats in a line may need shading; decide them in
// reading order, rejecting touching shades and repeated whites as we go.
function solve(n, digits) {
  const cand = digits.flatMap((d, i) => (digits.some((e, j) => j !== i && e === d && sameLine(n, i, j)) ? [i] : []));
  const dark = new Array(n * n).fill(false);
  const white = new Set();
  const walk = k => {
    if (k === cand.length) return connected(n, dark);
    const i = cand[k];
    if (!neighbours(n, i).some(j => dark[j])) {
      dark[i] = true;
      if (connected(n, dark) && walk(k + 1)) return true;
      dark[i] = false;
    }
    if ([...white].some(j => digits[j] === digits[i] && sameLine(n, i, j))) return false;
    white.add(i);
    if (walk(k + 1)) return true;
    white.delete(i);
    return false;
  };
  assert.ok(walk(0), "the digits must admit a valid shading");
  return dark;
}

const click = (button, x, y) => JSON.stringify({ type: "pointer", event: "release", button, is_click: true, x, y });

let played = 0;
for (const seed of [0n, 1n, 2n, 3n, 4n, 5n, 6n]) {
  const game = await WebWasmApp.instantiate(bytes, seed);
  const twin = await WebWasmApp.instantiate(bytes, seed);
  const initial = game.records();
  assert.deepEqual(initial, twin.records(), "same seed must produce the same deal");
  assert.equal(initial.app_id, "hitori");
  assert.equal(initial.won, false);
  assert.equal(initial.lost, false);
  assert.equal(initial.grade, "-");
  assert.ok(initial.budget >= 40 && initial.moves_left === initial.budget);
  assert.ok(game.view().includes("GOAL:") && game.view().includes("DANGER:"));
  assert.ok(game.view().includes("Buttons: ^ | < | v | > | select 1 1"));
  const n = initial.size;
  assert.ok([5, 6, 7, 8].includes(n));
  assert.ok(initial.duplicates.length > 0, "a fresh deal has repeats to resolve");
  assert.ok(initial.marks.every(row => row === ".".repeat(n)));
  const digits = initial.digits.join("").split("").map(Number);

  // Illegal moves change nothing but the ERROR notice.
  for (const bad of ["shade 0 1", `shade ${n + 1} 1`, "clear 1 1", "circle 1", "s", "nonsense", "next", "undo", click("primary", n, 0)]) {
    const before = JSON.parse(game.snapshot());
    game.update(1, bad);
    const after = JSON.parse(game.snapshot());
    assert.ok(after.notice.startsWith("ERROR:"), `illegal move gave no ERROR: ${bad}`);
    delete before.notice;
    delete after.notice;
    assert.deepEqual(after, before, `illegal move changed core state: ${bad}`);
  }

  // Touching shades are flagged, then undone.
  game.update(1, click("primary", 0, 0));
  game.update(1, click("primary", 1, 0));
  assert.deepEqual(game.records().touching, [0, 1]);
  game.update(1, click("primary", 0, 0));
  game.update(1, click("primary", 1, 0));
  game.update(1, click("secondary", 2, 0));
  assert.equal(game.records().marks[0][2], "o");
  game.update(1, click("secondary", 2, 0));

  const dark = solve(n, digits);
  const targets = dark.flatMap((d, i) => (d ? [i] : []));
  for (const [k, i] of targets.entries()) {
    assert.equal(game.records().won, false);
    game.update(1, click("primary", i % n, Math.floor(i / n)));
    if (k % 3 === 0 || k === targets.length - 1) {
      const saved = game.snapshot();
      const resumed = await WebWasmApp.instantiate(bytes, 0n);
      resumed.restore(saved);
      assert.equal(resumed.snapshot(), saved);
      assert.deepEqual(resumed.records(), game.records());
      assert.equal(resumed.view(), game.view());
    }
  }
  const done = game.records();
  assert.equal(done.won, true, `seed ${seed}: a valid shading should win`);
  assert.deepEqual(done.duplicates, []);
  assert.equal(done.connected, true);
  assert.equal(done.app_result.outcome, "won");
  assert.ok(["S", "A", "B", "C", "D"].includes(done.grade), `win grade: ${done.grade}`);
  assert.ok(game.view().includes("Buttons: next"));
  const after = JSON.parse(game.snapshot());
  game.update(1, click("primary", 0, 0));
  const rejected = JSON.parse(game.snapshot());
  assert.ok(rejected.notice.startsWith("ERROR:"));
  delete after.notice;
  delete rejected.notice;
  assert.deepEqual(rejected, after, "moves after the win are rejected");
  played += 1;
}
// Hint cap: three hints land, the fourth is refused with an ERROR.
{
  const game = await WebWasmApp.instantiate(bytes, 0n);
  for (let k = 0; k < 3; k++) game.update(1, "hint");
  assert.equal(game.records().hints_used, 3);
  game.update(1, "hint");
  assert.equal(game.records().hints_used, 3);
  assert.ok(game.records().notice.startsWith("ERROR:"));
  // Reset keeps cumulative hints and adds an attempt (no score farming).
  const freshScore = (await WebWasmApp.instantiate(bytes, 0n)).records().score;
  game.update(1, "reset");
  assert.equal(game.records().hints, 3);
  assert.equal(game.records().attempts, 1);
  assert.ok(game.records().score < freshScore);
}

// Loss: toggling one cell spends the whole budget and locks the board.
{
  const game = await WebWasmApp.instantiate(bytes, 0n);
  const budget = game.records().budget;
  for (let k = 0; k < budget + 5; k++) game.update(1, click("primary", 0, 0));
  const lost = game.records();
  assert.equal(lost.lost, true);
  assert.equal(lost.won, false);
  assert.equal(lost.grade, "F");
  assert.equal(lost.app_result.outcome, "lost");
  assert.ok(game.view().includes("LOST") && game.view().includes("Buttons: next"));
  game.update(1, "undo");
  assert.ok(game.records().notice.startsWith("ERROR:"), "undo cannot reopen a loss");
  game.update(1, "next");
  assert.equal(game.records().seed, 1);
  assert.equal(game.records().lost, false);
}
console.log(`Hitori web WASM solved and won ${played} seeded deals from the digits alone, plus hint-cap and loss paths`);
