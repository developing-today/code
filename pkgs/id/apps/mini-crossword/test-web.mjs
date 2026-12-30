// Run with Node after web/build.sh. The answer grids below are an
// independent oracle for numbering, solving, hidden answers and restore.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/mini-crossword-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const grids = [
  ["#CRAB", "WHITE", "AISLE", "SMEAR", "HENS#"],
  ["#RAFT", "HELLO", "OTTER", "GREEN", "SORT#"],
  ["#PEST", "COACH", "ALGAE", "RALLY", "TREE#"],
  ["DEEP#", "INLET", "EVADE", "TOTAL", "#YELL"],
  ["GEAR#", "RADAR", "ATONE", "MERGE", "#NEED"],
  ["#FLU#", "GRAND", "AUDIO", "PILOT", "#TEN#"],
  ["#VAT#", "TALON", "ALIKE", "RIVET", "#DEN#"],
  ["##BAG", "#CAGE", "EASEL", "AVID#", "TEN##"],
];
const open = (g, r, c) => r >= 0 && r < 5 && c >= 0 && c < 5 && g[r][c] !== "#";
const entriesOf = g => {
  const out = [];
  let n = 0;
  for (let r = 0; r < 5; r++) for (let c = 0; c < 5; c++) {
    if (!open(g, r, c)) continue;
    const across = !open(g, r, c - 1) && open(g, r, c + 1);
    const down = !open(g, r - 1, c) && open(g, r + 1, c);
    if (!across && !down) continue;
    n++;
    for (const [dir, dr, dc, ok] of [["across", 0, 1, across], ["down", 1, 0, down]]) {
      if (!ok) continue;
      let word = "";
      for (let k = 0; open(g, r + dr * k, c + dc * k); k++) word += g[r + dr * k][c + dc * k];
      out.push({ n, dir, word });
    }
  }
  return out;
};
const squash = line => line.slice(2).split(/\s+/).join("");
let checks = 0;
for (let p = 0; p < grids.length; p++) {
  const g = grids[p];
  const entries = entriesOf(g);
  app.update(1, `puzzle ${p + 1}`);
  const start = app.records().lines;
  // Clue numbers and lengths match the oracle's numbering.
  for (const dir of ["across", "down"]) {
    const heading = start.indexOf(dir === "across" ? "Across" : "Down");
    const listed = start.slice(heading + 1, heading + 6).map(line => line.match(/^(\d+)\..*\((\d)\)$/).slice(1).map(Number));
    assert.deepEqual(listed, entries.filter(e => e.dir === dir).map(e => [e.n, e.word.length]), `puzzle ${p + 1} ${dir}`);
  }
  // No answer appears in the records before it is entered.
  const fresh = JSON.stringify(app.records());
  for (const e of entries) assert.ok(!fresh.includes(e.word), `${e.word} leaked`);
  // Solve by across answers, restoring after every move.
  const solveDir = p % 2 ? "down" : "across";
  for (const e of entries.filter(e => e.dir === solveDir)) {
    app.update(1, `${solveDir} ${e.n} ${e.word.toLowerCase()}`);
    const snap = app.snapshot();
    const before = app.records().lines;
    app.update(1, "reset");
    app.restore(snap);
    assert.equal(snapshotBody(app.snapshot()), snapshotBody(snap));
    assert.deepEqual(app.records().lines, before);
    checks++;
  }
  assert.match(app.records().message, /^Solved! A clean solve/, `puzzle ${p + 1}`);
  // The grid's five rows follow its column-number header (1 2 3 4 5).
  const solved = app.records().lines;
  const header = solved.findIndex(line => squash(line) === "12345");
  const rows = solved.slice(header + 1, header + 6).map(squash);
  assert.deepEqual(rows, g, `grid ${p + 1}`);
  checks += 3;
}
// A wrong letter, a check and a reveal.
app.update(1, "puzzle 1");
app.update(1, "across 1 crag");
app.update(1, "check");
const firstRow = () => {
  const shown = app.records().lines;
  return shown[shown.findIndex(line => squash(line) === "12345") + 1];
};
assert.equal(firstRow(), "1 #  C  R  A  G!");
app.update(1, "reveal 1 5");
assert.equal(firstRow(), "1 #  C  R  A  B*");
// The tally sits above the button row and now counts reveals against the cap.
assert.ok(app.records().lines.some(line => /Checked \d+, revealed 1\/\d+,/.test(line)), "check and reveal tally");
console.log("Verified", checks, "numbering, solving and restore checks across", grids.length, "grids");
