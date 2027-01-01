import test from "node:test";
import assert from "node:assert/strict";
import { visibleHand } from "../player/club/parlor.mjs";
import { heartsAction } from "../player/touch/hearts.mjs";

const state = { viewer: "n", turn: "n", phase: "pass" };
function hand(...lines) {
  const panel = (title, rows) => ({
    attrs: { title }, children: [{ children: rows.map(text => ({ text })) }],
  });
  return visibleHand(JSON.stringify({ root: { children: [{ children: [
    panel("Journal", ["clubs: 2", "your turn, legal: [2C]"]),
    panel("Table", ["clubs: 3 4", "spades: K", ...lines]),
  ] }] } }));
}

test("pass choices come only from this seat's table, including after a pass", () => {
  const initial = hand("pass 3 cards left to e", "Buttons: [hint] [auto] [solo]");
  assert.deepEqual(heartsAction(state, initial).cards, ["3C", "4C", "KS"]);
  assert.match(initial.buttons, /\[auto\]/);
  const waiting = heartsAction(state, hand("you passed 3C 4C KS, waiting for the others"));
  assert.equal(waiting.verb, undefined);
  assert.match(waiting.status, /Waiting/);
  assert.equal(heartsAction({ ...state, viewer: "spectator" }, initial).cards, undefined);
});

test("play requires a legal held card on this viewer's turn", () => {
  const play = { ...state, phase: "play" };
  const table = hand("your turn, legal: [4C] [2C]");
  assert.deepEqual(heartsAction(play, table).cards, ["4C"]);
  assert.equal(heartsAction({ ...play, turn: "s" }, table).verb, undefined);
  assert.equal(heartsAction({ ...play, phase: "over" }, table).verb, undefined);
  assert.equal(heartsAction(play, hand("*** QUIT: reset", "your turn, legal: [4C]")).verb, undefined);
});
