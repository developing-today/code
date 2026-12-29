// Run with Node after web/build.sh. BigInt arithmetic is an independent oracle.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/lumber-boardfoot-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const fixed = (n, places) => {
  const unit = 10n ** places;
  const frac = String(n % unit).padStart(Number(places), "0").replace(/0+$/, "");
  return String(n / unit) + (frac ? "." + frac : "");
};
const round = (num, den) => (2n * num + den) / (2n * den);
const money = c => "$" + (c / 100n).toLocaleString("en-US") + "." + String(c % 100n).padStart(2, "0");
const feet = h => fixed(h, 2n) + (h === 100n ? " board foot" : " board feet");
let tested = 0;
function check(command, expected) {
  app.update(1, command);
  const lines = app.records().lines;
  assert.deepEqual(lines, expected, command);
  // Legacy snapshots are the bare command (plus the old `variant <n>`
  // record for a seeded set); a non-legacy ledger appends one additive
  // `meta <tier> <salt> <debt>` record.
  assert.match(snapshotBody(app.snapshot()), new RegExp("^" + command.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "( variant [1-3])?( meta [0-3] [0-9]+ [0-9]+)?$"), command);
  const snap = app.snapshot();
  app.update(1, "reset");
  app.restore(snap);
  assert.deepEqual(app.records().lines, lines, command);
  app.restore(command);
  assert.deepEqual(app.records().lines, lines, command);
  tested++;
}
check("board 2 6 8 10 4.50", ["8 board feet per board", "10 boards: 80 board feet", "At $4.50 per board foot: $360.00"]);
check("deck 4 3 140 5", ["21 boards across 3 m, each 4 m long", "84 m of decking in total", "They cover 3.04 m, so trim 40 mm off the last board"]);
// Sizes in hundredths of an inch or foot, prices in cents.
for (const t of [1n, 125n, 200n, 2400n]) {
  for (const w of [1n, 550n, 600n, 4800n]) {
    for (const l of [1n, 800n, 10000n]) {
      for (const n of [1n, 3n, 10000n]) {
        for (const p of [1n, 450n, 100000n]) {
          const product = t * w * l;
          const total = round(product * n, 120000n);
          const cmd = ["board", fixed(t, 2n), fixed(w, 2n), fixed(l, 2n), String(n), fixed(p, 2n)].join(" ");
          check(cmd, [
            feet(round(product, 120000n)) + " per board",
            n + (n === 1n ? " board: " : " boards: ") + feet(total),
            "At " + money(p) + " per board foot: " + money(round(total * p, 100n)),
          ]);
        }
      }
    }
  }
}
// Deck sides in centimetres, boards and gaps in millimetres.
for (const len of [1n, 400n, 99999n]) {
  for (const wide of [1n, 145n, 300n, 99999n]) {
    for (const face of [1n, 90n, 140n, 1000n]) {
      for (const gap of [0n, 5n, 100n]) {
        const span = wide * 10n;
        const boards = (span + face + gap - 1n) / (face + gap);
        const covered = boards * face + (boards - 1n) * gap;
        const last = covered === span ? "The boards fit the width exactly"
          : covered > span ? "They cover " + fixed(covered, 3n) + " m, so trim " + (covered - span) + " mm off the last board"
          : "They cover " + fixed(covered, 3n) + " m, leaving a " + (span - covered) + " mm gap at the edge";
        check(["deck", fixed(len, 2n), fixed(wide, 2n), String(face), String(gap)].join(" "), [
          boards + (boards === 1n ? " board" : " boards") + " across " + fixed(wide, 2n) + " m, each " + fixed(len, 2n) + " m long",
          fixed(boards * len * 10n, 3n) + " m of decking in total",
          last,
        ]);
      }
    }
  }
}
// Campaign: verbatim lowercase buttons, GOAL/DANGER/SCORE/GRADE rows,
// junk ERROR zero-change, hint debt surviving quit/restore and repaid
// from the next award, win escalates tier, loss eases it, salt re-deals.
const rows = () => app.records().lines.join("\n");
const has = (needle) => assert.ok(rows().includes(needle), needle + " in:\n" + rows());
app.restore("");
app.update(1, "play");
has("GOAL: clear 8/8");
has("SCORE: 0 GRADE: D");
has("DANGER:");
has("Buttons: [answer] [+] [-] [++] [--] [hint] [help] [score] [quit] [reset]");
const beforeJunk = snapshotBody(app.snapshot());
app.update(1, "xyzzy");
assert.equal(snapshotBody(app.snapshot()), beforeJunk, "junk keeps snapshot");
app.update(1, "hint");
app.update(1, "quit");
assert.match(snapshotBody(app.snapshot()), /meta 0 1 65$/, "hint + forfeit debt");
const debtSnap = app.snapshot();
app.update(1, "reset");
assert.match(snapshotBody(app.snapshot()), /meta 0 1 65$/, "reset keeps debt");
app.restore(debtSnap);
app.update(1, "play");
app.update(1, "answer 8");
has("SCORE: 60");
has("DEBT: 0");
app.restore("");
app.update(1, "play");
for (const answer of [8, 16, 80, 360, 21, 150, 720, 180]) app.update(1, "answer " + answer);
has("YOU WIN");
has("SCORE: 1980 GRADE: S");
has("Buttons: [next] [quit] [example] [help] [score] [reset]");
app.update(1, "next");
has("TIER: 1/3 SALT: 1");
app.restore("");
app.update(1, "play");
for (let i = 0; i < 9; i++) app.update(1, "answer 1");
has("GAME OVER");
has("GRADE: D");
app.update(1, "next");
has("TIER: 0/3 SALT: 1");
console.log("Verified", tested, "estimates and restores, plus campaign flows");
