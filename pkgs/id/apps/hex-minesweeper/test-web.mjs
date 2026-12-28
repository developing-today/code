// Usage: node pkgs/id/apps/hex-minesweeper/test-web.mjs after building the web target.
// Oracle: the browser WASM records show only the board as the player sees it
// until the game ends. For each seed this test loses one game on purpose to
// read the mines from the final board, then plays a fresh game with the same
// seed and first reveal (which fixes the same mines), flags every mine with
// secondary clicks and opens every other cell with primary clicks, checking
// snapshot round trips, illegal-move rejection and the win.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// A refused command may explain itself in the saved notice, and changes
// nothing else.
const withoutNotice = (text) => {
  const doc = JSON.parse(text);
  delete doc.notice;
  return JSON.stringify(doc);
};

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/hex-minesweeper-web.wasm", import.meta.url));

const click = (button, x, y) => JSON.stringify({ type: "pointer", event: "release", button, is_click: true, x, y });
const cellsOf = board => board.flatMap((row, y) => [...row].map((ch, x) => ({ x, y, ch })));

async function roundTrip(game) {
  const saved = game.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 0n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved);
  assert.deepEqual(resumed.records(), game.records());
  assert.equal(resumed.view(), game.view());
}

let won = 0;
for (const seed of [0n, 1n, 2n, 3n, 4n, 5n]) {
  const scout = await WebWasmApp.instantiate(bytes, seed);
  const initial = scout.records();
  const radius = initial.radius;
  assert.ok([3, 4, 5].includes(radius));
  assert.equal(initial.board.length, 2 * radius + 1);
  assert.equal(cellsOf(initial.board).length, 3 * radius * (radius + 1) + 1);
  assert.ok(cellsOf(initial.board).every(c => c.ch === "#"));
  assert.equal(initial.status, "playing");

  for (const bad of ["reveal 0 1", `reveal ${2 * radius + 2} 1`, "chord 1 1", "reveal 1", "nonsense", click("primary", 2 * radius + 1, 0)]) {
    const before = withoutNotice(scout.snapshot());
    scout.update(1, bad);
    assert.equal(withoutNotice(scout.snapshot()), before, `illegal move changed state: ${bad}`);
  }

  // The first reveal is always safe and opens an area.
  const first = { x: radius, y: radius };
  scout.update(1, click("primary", first.x, first.y));
  let rec = scout.records();
  assert.equal(rec.status, "playing");
  assert.ok(rec.revealed >= 7, "the first reveal opens the cell and its neighbours");
  assert.ok(rec.board.every(row => !row.includes("*") && !row.includes("X")), "mines stay hidden while playing");

  // Reveal hidden cells in reading order until a mine goes off.
  while (scout.records().status === "playing") {
    const next = cellsOf(scout.records().board).find(c => c.ch === "#");
    assert.ok(next, "a playing board has a hidden cell");
    scout.update(1, click("primary", next.x, next.y));
  }
  rec = scout.records();
  if (rec.status === "won") continue; // every guess was safe: nothing left to learn
  assert.equal(rec.app_result.outcome, "lost");
  const mines = cellsOf(rec.board).filter(c => c.ch === "*" || c.ch === "X");
  assert.equal(mines.length, rec.mines);
  const after = withoutNotice(scout.snapshot());
  scout.update(1, click("primary", 0, 0));
  assert.equal(withoutNotice(scout.snapshot()), after, "moves after the end are rejected");

  // Replay with the same seed and first reveal, flag the mines, open the rest.
  const game = await WebWasmApp.instantiate(bytes, seed);
  game.update(1, click("primary", first.x, first.y));
  const isMine = c => mines.some(m => m.x === c.x && m.y === c.y);
  for (const [k, m] of mines.entries()) {
    game.update(1, click("secondary", m.x, m.y));
    assert.equal(game.records().board[m.y][m.x], "F");
    if (k === 0) {
      game.update(1, click("secondary", m.x, m.y));
      assert.equal(game.records().board[m.y][m.x], "#", "a second secondary click removes the flag");
      game.update(1, click("secondary", m.x, m.y));
    }
  }
  await roundTrip(game);
  let steps = 0;
  for (;;) {
    const next = cellsOf(game.records().board).find(c => c.ch === "#" && !isMine(c));
    if (!next) break;
    assert.equal(game.records().status, "playing");
    game.update(1, click("primary", next.x, next.y));
    steps += 1;
    if (steps % 5 === 0) await roundTrip(game);
  }
  const done = game.records();
  assert.equal(done.status, "won", `seed ${seed}: opening every safe cell should win`);
  assert.equal(done.app_result.outcome, "won");
  await roundTrip(game);
  const final = withoutNotice(game.snapshot());
  game.update(1, click("secondary", 0, 0));
  assert.equal(withoutNotice(game.snapshot()), final, "moves after the win are rejected");
  won += 1;
}
assert.ok(won >= 3, "most seeds should give a loss to learn from");
console.log(`Hex Minesweeper web WASM learned the mines and cleared ${won} seeded boards`);
