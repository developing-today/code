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
  assert.ok(game.view().includes("Buttons: [step] [step 10] [hint] [restart] [load blank]"), "declared state-aware button row");
  assert.ok(game.view().includes("GOAL:") && game.view().includes("grade "), "goal and grade visible");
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
  const frozen = game.records();
  assert.ok(!game.view().includes("[step]"), `${name} no dead step button after the verdict`);
  game.update(1, "step");
  assert.equal(game.records().board, frozen.board, `${name} board is terminal after the verdict`);
  assert.equal(game.records().tick, frozen.tick);
  assert.equal(game.records().moves, frozen.moves, "a refused step costs no move");
  assert.ok(game.view().includes("Notice: Challenge over"), `${name} refusal explains itself`);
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

for (const bad of ["", "nonsense", "{nonsense", "step 0", "step 101", "step 5 please", "wire 24 0", "line 0 0 5 2", "erase 0 1", "load nowhere"]) {
  const before = lab.records();
  lab.update(1, bad);
  assert.equal(lab.records().board, before.board, `illegal command changed the board: ${bad}`);
  assert.equal(lab.records().tick, before.tick);
  assert.equal(lab.records().moves, before.moves, `illegal command cost a move: ${bad}`);
  assert.ok(lab.view().includes("Notice:"), `illegal command explains itself: ${bad}`);
}
// A non-click or off-board pointer release is not a command attempt: silent.
for (const bad of [tap(5, 6, false), tap(30, 1)]) {
  const before = lab.snapshot();
  lab.update(1, bad);
  assert.equal(lab.snapshot(), before, `pointer non-command changed state: ${bad}`);
}

// Button-only play: labels taken from the declared Buttons row win the wire,
// bank and escalate on next, and lose then restart the blank. next is locked
// before a win, load starts a fresh run, and the hint costs points.
async function press(game, label) {
  assert.ok(game.view().includes(`[${label}]`), `button [${label}] is offered`);
  game.update(1, label);
}
const buttons = await WebWasmApp.instantiate(bytes, 1n);
buttons.update(1, "next");
assert.equal(buttons.records().preset, "wire", "next is locked before a win");
assert.ok(buttons.view().includes("Notice: next is locked"));
await press(buttons, "step 10");
await press(buttons, "step 10");
assert.equal(buttons.records().app_result.outcome, "won");
assert.equal(buttons.records().grade, "S");
await press(buttons, "next");
assert.equal(buttons.records().level, 2);
assert.ok(buttons.records().banked > 0);
await press(buttons, "load wire");
assert.equal(buttons.records().level, 1, "load cannot replay a preset at a high level");
assert.equal(buttons.records().banked, 0, "load clears banked score");
const blankButtons = await WebWasmApp.instantiate(bytes, 0n);
for (let i = 0; i < 3; i++) await press(blankButtons, "step 10");
assert.equal(blankButtons.records().app_result.outcome, "lost");
assert.equal(blankButtons.records().grade, "F");
await press(blankButtons, "restart");
assert.equal(blankButtons.records().app_result.outcome, "in_progress");
const hinted = await WebWasmApp.instantiate(bytes, 1n);
hinted.update(1, "hint");
hinted.update(1, "step 100");
const clean = await WebWasmApp.instantiate(bytes, 1n);
clean.update(1, "step 100");
assert.equal(hinted.records().score, clean.records().score - 100, "the hint is not free");
assert.equal(hinted.records().grade, "B", "the hint caps the grade");
// The probe cannot be chased for goal pulses, and heads cannot be injected
// partway down the wire to mint them: injection is source-only.
const chased = await WebWasmApp.instantiate(bytes, 1n);
chased.update(1, "probe 3 1");
chased.update(1, "step");
assert.equal(chased.records().pulses, 0, "a chased probe earns no goal pulse");
const near = await WebWasmApp.instantiate(bytes, 1n);
const nearBoard = near.records().board;
for (const inject of ["head 20 1", "head 18 0", "tail 10 1", "cycle 10 1"]) {
  near.update(1, inject);
  assert.equal(near.records().board, nearBoard, `mid-board injection refused: ${inject}`);
  assert.ok(near.view().includes("Notice: Electron injection is source-only"), `injection explains itself: ${inject}`);
}
near.update(1, "step 100");
assert.equal(near.records().app_result.outcome, "won", "the honest electron still wins");
// Restart hides a paid hint but does not refund it.
const hintRestart = await WebWasmApp.instantiate(bytes, 1n);
hintRestart.update(1, "hint");
hintRestart.update(1, "restart");
assert.equal(hintRestart.records().hint_used, 1, "restart keeps the hint paid");
hintRestart.update(1, "step 100");
assert.equal(hintRestart.records().score, clean.records().score - 100, "no hint refund via restart");
assert.equal(hintRestart.records().grade, "B", "the grade cap survives restart");
// A fabricated legacy (version-1) snapshot is a free sandbox, not a farm:
// it may skip presets, but winning there banks nothing and raises no level.
const legacySeed = await WebWasmApp.instantiate(bytes, 1n);
const legacyDoc = JSON.stringify({ version: 1, seed: 1, history: [], tick: 0, board: legacySeed.records().board, hash: legacySeed.records().hash });
const legacy = await WebWasmApp.instantiate(bytes, 0n);
legacy.restore(legacyDoc);
legacy.update(1, "next");
assert.equal(legacy.records().preset, "clock", "legacy next still advances freely");
assert.equal(legacy.records().level, 1);
assert.equal(legacy.records().banked, 0);
const legacyWon = await WebWasmApp.instantiate(bytes, 0n);
legacyWon.restore(legacyDoc);
legacyWon.update(1, "step 100");
assert.equal(legacyWon.records().app_result.outcome, "won");
assert.ok(legacyWon.view().includes("legacy lab: no score is banked"), "legacy WIN line promises no bank");
legacyWon.update(1, "next");
assert.equal(legacyWon.records().level, 1, "legacy win raises no level");
assert.equal(legacyWon.records().banked, 0, "legacy win banks nothing");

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
