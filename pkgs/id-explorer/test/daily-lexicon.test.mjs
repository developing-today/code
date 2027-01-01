import assert from "node:assert/strict";
import { test } from "node:test";
import { tables } from "../player/touch/tables.mjs";

test("Daily Lexicon names each guest mark and keeps the strongest mark on each key", () => {
  // Oracle: the guest's bracketed marks, including a spent duplicate E.
  const screen = tables["daily-lexicon"]({
    r: { day: 12, attempts: 2, status: "playing" },
    state: {},
    text: "  1. CRANE [.Y..Y]\n  2. FEVER [G..GG]\n  3. ----- [     ]",
  });
  assert.deepEqual(screen.cells.items.slice(0, 10).map(item => item.name), [
    "C, absent", "R, present elsewhere", "A, absent", "N, absent", "E, present elsewhere",
    "F, correct", "E, absent", "V, absent", "E, correct", "R, correct",
  ]);
  const keys = screen.groups.flatMap(group => group.items);
  const name = letter => keys.find(item => item.t === letter).name;
  assert.equal(name("E"), "E, correct");
  assert.equal(name("R"), "R, correct");
  assert.equal(name("C"), "C, absent");
  assert.equal(name("Q"), undefined);
  assert.equal(screen.cells.items[10].name, undefined);
});
