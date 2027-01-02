import assert from "node:assert/strict";
import { test } from "node:test";
import { readCrossword } from "../player/touch/mini-crossword.mjs";
import { resolveToolDescriptor } from "../player/touch/tool-form.mjs";
import { jobCommands } from "../player/touch/tools.mjs";

test("oracle: puzzle 6 shares 1 Across and 1 Down at row 1 column 2", () => {
  const lines = [
    "Puzzle 6 of 16 (round 1), cursor at row 1, column 2 typing across",
    "GOAL",
    "  1  2  3  4  5",
    "1 #  F* L  X! #",
    "2 _  _  _  _  _",
    "3 _  _  _  _  _",
    "4 _  _  _  _  _",
    "5 #  _  _  _  #",
    "Across",
    "1. Winter bug (3)",
    "4. (5)",
    "6. (5)",
    "7. (5)",
    "8. (3)",
    "Down",
    "1. (5)",
    "2. (5)",
    "3. (5)",
    "4. (3)",
    "5. (3)",
  ];
  const board = readCrossword(lines);
  assert.equal(board.cursor, 1);
  assert.equal(board.active.label, "1. Winter bug (3)");
  assert.deepEqual(board.active.positions, [1, 2, 3]);
  assert.deepEqual(board.cells.slice(0, 5), ["#", "F*", "L", "X!", "#"]);
  lines[0] = lines[0].replace("across", "down");
  assert.deepEqual(readCrossword(lines).active.positions, [1, 6, 11, 16, 21]);
  assert.equal(readCrossword(lines.slice(0, 8)), null);
});

test("oracle: both word forms start blank and send the guest's answer grammar", () => {
  const { jobs } = resolveToolDescriptor("mini-crossword");
  for (const job of jobs.slice(0, 2)) {
    assert.equal(job.fields[1].start, "");
    assert.deepEqual(jobCommands(job, ["1", "FLU"]), [
      job.name.toLowerCase() + " 1 FLU",
    ]);
  }
});
