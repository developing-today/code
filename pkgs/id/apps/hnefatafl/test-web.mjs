// Usage: node pkgs/id/apps/hnefatafl/test-web.mjs after building the web target.
// Oracle: the browser WASM must show the opening with coordinates, GOAL and a
// declared Buttons row, accept typed and JSON moves alike, refuse illegal ones
// with a notice (board unchanged), round-trip its snapshot, capture
// custodially, and end the game when four attackers close on the king.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/hnefatafl-web.wasm", import.meta.url),
);

const game = await WebWasmApp.instantiate(bytes, 7n);
let rec = game.records();
assert.equal(rec.board.length, 121);
assert.deepEqual(
  [rec.turn, rec.phase, rec.plies, rec.attackers, rec.defenders, rec.king],
  ["attackers", "playing", 0, 24, 12, "f6"],
);
assert.match(game.view(), /10 \.\.\.\.\.A\.\.\.\.\./);
assert.match(game.view(), / {3}abcdefghijk/);
assert.match(game.view(), /GOAL: attackers surround/);
assert.match(game.view(), /DANGER: none/);
assert.match(game.view(), /grade C/);
assert.match(game.view(), /Buttons: \[cpu\] \[cpu attackers\] \[hint\] \[reset\] \[help\]/);

for (const bad of ["q", "f10 f9 f8", "a1 a2", "f11 f10", "tick"]) {
  const before = game.records();
  game.update(1, bad);
  const after = game.records();
  assert.deepEqual(
    [after.board, after.turn, after.plies],
    [before.board, before.turn, before.plies],
    `rejected input changed the game: ${bad}`,
  );
  assert.match(game.view(), /Unknown command|Illegal move/, `no notice for: ${bad}`);
}
// A verbatim Buttons label works, brackets and case included; hint is capped.
const hinted = await WebWasmApp.instantiate(bytes, 7n);
hinted.update(1, "[Hint]");
assert.match(hinted.view(), /Hint 1\/3 \(-15 grade pts\): try/);
assert.equal(hinted.records().hints_used, 1);
const canonical = await WebWasmApp.instantiate(bytes, 7n);
canonical.update(1, "  CPU   Attackers ");
assert.equal(canonical.records().cpu, "attackers");
assert.equal(canonical.records().plies, 1, "CPU attackers opens at once");
canonical.update(1, "cpu off");
assert.equal(canonical.records().cpu, "attackers", "CPU side locked mid-game");
assert.match(canonical.view(), /locked/);
game.update(1, "f10 e10");
rec = game.records();
assert.deepEqual(
  [rec.turn, rec.plies, rec.board[15], rec.board[16]],
  ["defenders", 1, "A", "."],
);
const json = await WebWasmApp.instantiate(bytes, 7n);
json.update(1, '{"kind":"move","from":16,"to":15}');
assert.equal(json.snapshot(), game.snapshot(), "typed and JSON moves agree");

const resumed = await WebWasmApp.instantiate(bytes, 0n);
resumed.restore(game.snapshot());
assert.equal(resumed.snapshot(), game.snapshot());
assert.equal(resumed.view(), game.view());

// A custodial capture, then the king closed in on four sides.
const blank = (pieces) => {
  const cells = Array(121).fill(".");
  for (const [at, piece] of pieces) cells[at] = piece;
  return cells.join("");
};
const position = (pieces, turn) =>
  JSON.stringify({
    version: 1,
    board: blank(pieces),
    seed: 0,
    turn,
    phase: "playing",
    winner: "",
    plies: 0,
  });
const capture = await WebWasmApp.instantiate(bytes, 0n);
capture.restore(
  position(
    [
      [100, "K"],
      [35, "D"],
      [34, "A"],
      [47, "A"],
    ],
    "attackers",
  ),
);
assert.equal(capture.records().defenders, 1, "the crafted position restores");
capture.update(1, "d7 d8");
rec = capture.records();
assert.deepEqual(
  [rec.defenders, rec.attackers, rec.board[35], rec.phase],
  [0, 2, ".", "playing"],
);

const siege = await WebWasmApp.instantiate(bytes, 0n);
siege.restore(
  position(
    [
      [38, "K"],
      [27, "A"],
      [37, "A"],
      [39, "A"],
      [52, "A"],
    ],
    "attackers",
  ),
);
assert.equal(siege.records().king, "f8");
siege.update(1, "i7 f7");
rec = siege.records();
assert.deepEqual([rec.phase, rec.winner], ["finished", "attackers"]);
assert.match(siege.view(), /The attackers win \(capture\)\./);
assert.match(siege.view(), /Buttons: \[next\]/);
const over = siege.snapshot();
siege.update(1, "f9 f10");
assert.equal(siege.records().board, JSON.parse(over).board, "moves after the end do not move pieces");
assert.match(siege.view(), /Game over/);
const kept = await WebWasmApp.instantiate(bytes, 0n);
kept.restore(over);
assert.deepEqual(kept.records(), siege.records());
siege.update(1, "reset");
assert.equal(siege.records().plies, 0);
console.log(
  "hnefatafl web WASM: typed moves, a custodial capture and a four-sided king capture",
);
