// Usage: node pkgs/id/apps/fillomino/test-web.mjs after building the web target.
// Oracle: the browser WASM records expose only the clues and the player's
// numbers. This test counts the solutions of each deal with an independent
// exhaustive search (numbers 1 to 9), requires exactly one, plays it with
// pointer clicks, and checks snapshot round trips and the win.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/fillomino-web.wasm", import.meta.url),
);

function neighbors(n, i) {
  const r = Math.floor(i / n),
    c = i % n,
    out = [];
  if (r > 0) out.push(i - n);
  if (r < n - 1) out.push(i + n);
  if (c > 0) out.push(i - 1);
  if (c < n - 1) out.push(i + 1);
  return out;
}

// Place whole regions, always covering the first uncovered cell, until the
// grid is full; stop after `limit` solutions.
function solutions(n, clues, limit = 2) {
  const N = n * n,
    value = new Array(N).fill(0),
    done = new Array(N).fill(false),
    found = [];
  const regions = (start, k) => {
    const allowed = (i) => !done[i] && (clues[i] === 0 || clues[i] === k);
    const out = new Map(),
      seen = new Set();
    const grow = (region, frontier) => {
      if (region.size === k) {
        const key = [...region].sort((a, b) => a - b).join(",");
        out.set(key, [...region]);
        return;
      }
      for (const f of [...frontier].sort((a, b) => a - b)) {
        const next = new Set(region).add(f);
        const key = [...next].sort((a, b) => a - b).join(",");
        if (seen.has(key)) continue;
        seen.add(key);
        const nf = new Set(frontier);
        neighbors(n, f)
          .filter(allowed)
          .forEach((x) => nf.add(x));
        next.forEach((x) => nf.delete(x));
        grow(next, nf);
      }
    };
    grow(new Set([start]), new Set(neighbors(n, start).filter(allowed)));
    return [...out.values()];
  };
  const search = () => {
    if (found.length >= limit) return;
    const s = done.indexOf(false);
    if (s < 0) return void found.push([...value]);
    for (const k of clues[s] ? [clues[s]] : [1, 2, 3, 4, 5, 6, 7, 8, 9]) {
      for (const region of regions(s, k)) {
        const inside = new Set(region);
        const touches = region.some((i) =>
          neighbors(n, i).some(
            (j) =>
              !inside.has(j) &&
              ((done[j] && value[j] === k) || (!done[j] && clues[j] === k)),
          ),
        );
        if (touches) continue;
        region.forEach((i) => {
          done[i] = true;
          value[i] = k;
        });
        search();
        region.forEach((i) => {
          done[i] = false;
          value[i] = 0;
        });
        if (found.length >= limit) return;
      }
    }
  };
  search();
  return found;
}

const click = (button, x, y) =>
  JSON.stringify({
    type: "pointer",
    event: "release",
    button,
    is_click: true,
    x,
    y,
  });

let played = 0;
for (const seed of [0n, 1n, 2n, 3n, 4n, 5n, 6n, 7n, 8n]) {
  const game = await WebWasmApp.instantiate(bytes, seed);
  const twin = await WebWasmApp.instantiate(bytes, seed);
  const initial = game.records();
  assert.deepEqual(
    initial,
    twin.records(),
    "same seed must produce the same deal",
  );
  assert.equal(initial.won, false);
  assert.ok(!("solution" in initial), "the records never hold the solution");
  const n = initial.size;
  assert.ok([5, 6, 7].includes(n));
  const clues = initial.clues.flatMap((row) =>
    [...row].map((ch) => (ch === "." ? 0 : Number(ch))),
  );
  const clueCell = clues.findIndex((v) => v > 0);

  for (const bad of [
    "set 0 1 1",
    `set ${n + 1} 1 1`,
    "set 1 1 0",
    "clear 1 1",
    "nonsense",
    click("primary", n, 0),
    click("primary", clueCell % n, Math.floor(clueCell / n)),
  ]) {
    const before = game.snapshot();
    game.update(1, bad);
    assert.equal(game.snapshot(), before, `illegal move changed state: ${bad}`);
  }

  const found = solutions(n, clues);
  assert.equal(
    found.length,
    1,
    `seed ${seed}: the clues must have exactly one solution`,
  );
  const answer = found[0];
  const targets = answer.flatMap((v, i) => (clues[i] === 0 ? [i] : []));
  for (const [k, i] of targets.entries()) {
    assert.equal(game.records().won, false);
    for (let step = 0; step < answer[i]; step++)
      game.update(1, click("primary", i % n, Math.floor(i / n)));
    if (k % 6 === 0 || k === targets.length - 1) {
      const saved = game.snapshot();
      const resumed = await WebWasmApp.instantiate(bytes, 0n);
      resumed.restore(saved);
      assert.equal(resumed.snapshot(), saved);
      assert.deepEqual(resumed.records(), game.records());
      assert.equal(resumed.view(), game.view());
    }
  }
  const done = game.records();
  assert.equal(
    done.won,
    true,
    `seed ${seed}: writing the unique solution should win`,
  );
  assert.equal(done.settled, n * n);
  assert.equal(done.app_result.outcome, "won");
  const after = game.snapshot();
  game.update(1, click("primary", targets[0] % n, Math.floor(targets[0] / n)));
  assert.equal(game.snapshot(), after, "moves after the win are rejected");
  played += 1;
}
console.log(
  `Fillomino web WASM: ${played} seeded deals had exactly one solution and were won by clicks`,
);
