// Usage: node pkgs/id/apps/wireworld-lab/test-web.mjs after building the web target.
// Oracle: an independent JavaScript Wireworld stepper. Every preset is stepped
// in the browser WASM and in the oracle and the boards must match tick for
// tick; drawing commands and pointer taps must edit the expected cells; the
// same script must give the same hash; a snapshot restored at any step must
// continue exactly like the uninterrupted run; illegal input changes nothing.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");

const W = 24;
const H = 12;
const bytes = await readFile(new URL("./web/wireworld-lab-web.wasm", import.meta.url));

function stepBoard(board) {
  const cells = [...board];
  return cells
    .map((cell, i) => {
      if (cell === "H") return "t";
      if (cell === "t") return "#";
      if (cell !== "#") return ".";
      const x = i % W;
      const y = Math.floor(i / W);
      let heads = 0;
      for (let dy = -1; dy <= 1; dy++) {
        for (let dx = -1; dx <= 1; dx++) {
          if ((dx || dy) && x + dx >= 0 && x + dx < W && y + dy >= 0 && y + dy < H && cells[(y + dy) * W + x + dx] === "H") heads++;
        }
      }
      return heads === 1 || heads === 2 ? "H" : "#";
    })
    .join("");
}

const tap = (x, y, isClick = true) =>
  JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: isClick, x, y });

async function checkRoundTrip(game) {
  const saved = game.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 0n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved);
  assert.deepEqual(resumed.records(), game.records());
  assert.deepEqual(resumed.view(), game.view());
  for (const cmd of ["restart", "step 9", "wire 0 0", "step 4"]) {
    game.update(1, cmd);
    resumed.update(1, cmd);
  }
  assert.equal(resumed.records().hash, game.records().hash, "a restored lab continues identically");
  return saved;
}

let ticks = 0;
// Each preset is an arcade challenge played to its verdict: stepping matches
// the oracle tick for tick until the win/lose tick, then the board is
// terminal until hint/next/restart.
const verdicts = { blank: [30, "lost"], wire: [19, "won"], clock: [44, "won"], diode: [17, "won"] };
for (const name of ["blank", "wire", "clock", "diode"]) {
  const game = await WebWasmApp.instantiate(bytes, 0n);
  game.update(1, `load ${name}`);
  let board = game.records().board;
  assert.equal(game.records().preset, name);
  assert.equal(board.length, W * H);
  assert.ok(game.view().includes("[step] [step 10] [hint] [next] [restart]"), "declared button row");
  for (let t = 1; t <= 60 && game.records().app_result.outcome === "in_progress"; t++) {
    game.update(1, "step");
    board = stepBoard(board);
    assert.equal(game.records().board, board, `${name} differs from the oracle at tick ${t}`);
    assert.equal(game.records().tick, t);
    ticks++;
  }
  const [verdictTick, outcome] = verdicts[name];
  assert.equal(game.records().tick, verdictTick, `${name} verdict tick`);
  assert.equal(game.records().app_result.outcome, outcome, `${name} verdict`);
  const frozen = game.snapshot();
  game.update(1, "step");
  assert.equal(game.snapshot(), frozen, `${name} board commands are terminal after the verdict`);
  game.update(1, "hint");
  assert.ok(game.view().includes("Hint:"), `${name} hint shows`);
  if (outcome === "won") {
    game.update(1, "next");
    assert.equal(game.records().level, 2, `${name} next banks the win and escalates`);
    assert.equal(game.records().app_result.outcome, "in_progress");
  } else {
    game.update(1, "restart");
    assert.equal(game.records().tick, 0, `${name} restart retries`);
    assert.equal(game.records().app_result.outcome, "in_progress");
  }
}

// Seeds pick the presets in order, and the same seed gives the same lab.
for (let seed = 0n; seed < 8n; seed++) {
  const a = await WebWasmApp.instantiate(bytes, seed);
  const b = await WebWasmApp.instantiate(bytes, seed);
  assert.deepEqual(a.records(), b.records());
  assert.equal(a.records().preset, ["blank", "wire", "clock", "diode"][Number(seed % 4n)]);
}

// The clock pulses every 14 ticks at its probe; the diode passes one way only.
const clock = await WebWasmApp.instantiate(bytes, 2n);
clock.update(1, "step 47"); // stops at the winning tick 44
assert.equal(clock.records().trace.replace(/[^H]/g, "").length, 3);
assert.deepEqual([...clock.records().trace.matchAll(/H/g)].map(m => m.index + 1), [16, 30, 44]);
const diode = await WebWasmApp.instantiate(bytes, 3n);
diode.update(1, "step 40");
assert.equal([...diode.records().trace.matchAll(/H/g)].length, 1);
const reverse = await WebWasmApp.instantiate(bytes, 3n);
reverse.update(1, "probe 3 6");
reverse.update(1, "step 40");
assert.ok(!reverse.records().trace.includes("H"), "the reversed diode blocks the electron");

// Drawing and pointer taps edit the expected cells.
const lab = await WebWasmApp.instantiate(bytes, 0n);
lab.update(1, "line 2 3 9 3");
lab.update(1, "line 0 5 4 9");
lab.update(1, tap(5, 6));
lab.update(1, tap(5, 6));
lab.update(1, "tail 2 3");
const drawn = lab.records().board;
for (let x = 3; x <= 9; x++) assert.equal(drawn[3 * W + x], "#");
for (let k = 0; k <= 4; k++) assert.equal(drawn[(5 + k) * W + k], "#");
assert.equal(drawn[3 * W + 2], "t");
assert.equal(drawn[6 * W + 5], "H");
assert.equal(lab.records().conductors, 7 + 5);

for (const bad of ["", "nonsense", "step 0", "step 101", "wire 24 0", "line 0 0 5 2", "erase 0 1", "load nowhere", tap(5, 6, false), tap(30, 1)]) {
  const before = lab.snapshot();
  lab.update(1, bad);
  assert.equal(lab.snapshot(), before, `illegal command changed state: ${bad}`);
}

// Replay determinism and restores at every step of a script.
const script = ["load clock", "step 10", "line 20 2 20 8", "probe 20 8", "step 25", "erase 5 3", tap(22, 2), "step 7"];
const first = await WebWasmApp.instantiate(bytes, 1n);
const second = await WebWasmApp.instantiate(bytes, 1n);
for (const cmd of script) {
  first.update(1, cmd);
  second.update(1, cmd);
  assert.equal(first.records().hash, second.records().hash);
  const copy = await WebWasmApp.instantiate(bytes, 1n);
  copy.restore(first.snapshot());
  assert.equal(copy.snapshot(), first.snapshot());
}
await checkRoundTrip(first);
first.update(1, "reset");
assert.deepEqual(first.records(), (await WebWasmApp.instantiate(bytes, 1n)).records(), "reset returns to the seeded lab");
console.log(`Wireworld Lab web WASM matched the oracle for ${ticks} preset ticks and verified replay and restores`);
