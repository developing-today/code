// Usage: node pkgs/id/apps/hnefatafl/test-web.mjs after building the web target.
// Oracle: the browser WASM must show the opening with coordinates, accept typed
// and JSON moves alike, refuse illegal ones, round-trip its snapshot, capture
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

for (const bad of ["q", "f10 f9 f8", "a1 a2", "f11 f10", "tick"]) {
  const before = game.snapshot();
  game.update(1, bad);
  assert.equal(game.snapshot(), before, `ignored input changed state: ${bad}`);
}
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
assert.match(siege.view(), /The attackers win\./);
const over = siege.snapshot();
siege.update(1, "f9 f10");
assert.equal(siege.snapshot(), over, "moves after the end are ignored");
const kept = await WebWasmApp.instantiate(bytes, 0n);
kept.restore(over);
assert.deepEqual(kept.records(), siege.records());
siege.update(1, "reset");
assert.equal(siege.records().plies, 0);
console.log(
  "hnefatafl web WASM: typed moves, a custodial capture and a four-sided king capture",
);
