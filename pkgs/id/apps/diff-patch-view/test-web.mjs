// Run with Node after web/build.sh. A seeded generator writes unified diffs
// and counts them independently of the app.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
const file = new URL("./web/diff-patch-view-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));

let seed = 12345;
const rand = n => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  return Math.floor((seed / 2147483648) * n);
};
const plural = (n, w) => (n === 1 ? "1 " + w : n + " " + w + "s");
const words = ["alpha", "beta", "--- dashes", "+++ pluses", "x\\y", "  spaced", "tab\there", "end"];

// One hunk: a run of context, removed, added and context lines.
const makeHunk = (oldStart, newStart) => {
  const body = [];
  let adds = 0, dels = 0, oldLen = 0, newLen = 0;
  const parts = 1 + rand(3);
  for (let p = 0; p < parts; p++) {
    for (let i = rand(3); i > 0; i--) { body.push(" " + words[rand(words.length)]); oldLen++; newLen++; }
    for (let i = rand(3); i > 0; i--) { body.push("-" + words[rand(words.length)]); oldLen++; dels++; }
    for (let i = rand(3); i > 0; i--) { body.push("+" + words[rand(words.length)]); newLen++; adds++; }
  }
  if (oldLen === 0 && newLen === 0) { body.push(" keep"); oldLen++; newLen++; }
  const range = (s, l) => (l === 1 && rand(2) === 0 ? String(s) : s + "," + l);
  const header = "@@ -" + range(oldStart, oldLen) + " +" + range(newStart, newLen) + " @@";
  return { header, body, adds, dels };
};

let tested = 0;
for (let round = 0; round < 60; round++) {
  const fileCount = 1 + rand(3);
  const diff = [];
  const files = [];
  const hunks = [];
  for (let f = 0; f < fileCount; f++) {
    const name = "dir/file" + f + ".txt";
    if (rand(2)) diff.push("diff --git a/" + name + " b/" + name);
    diff.push("--- a/" + name, "+++ b/" + name);
    files.push(name);
    let at = 1 + rand(20);
    for (let h = 1 + rand(3); h > 0; h--) {
      const hunk = makeHunk(at, at + rand(5));
      hunk.file = f;
      diff.push(hunk.header, ...hunk.body);
      hunks.push(hunk);
      at += 30;
    }
  }
  const sum = list => "+" + list.reduce((a, h) => a + h.adds, 0) + " -" + list.reduce((a, h) => a + h.dels, 0);
  const expected = [plural(files.length, "file") + ", " + plural(hunks.length, "hunk") + ", " + sum(hunks)];
  files.forEach((name, f) => {
    const mine = hunks.map((h, i) => ({ h, k: i + 1 })).filter(e => e.h.file === f);
    expected.push(name + ": " + plural(mine.length, "hunk") + ", " + sum(mine.map(e => e.h)));
    for (const e of mine) expected.push("  hunk " + e.k + " " + e.h.header + " +" + e.h.adds + " -" + e.h.dels);
  });
  const shown = expected.length > 40 ? [...expected.slice(0, 39), "... and " + plural(expected.length - 39, "more line")] : expected;

  // Line by line, then all at once.
  app.update(1, "paste");
  for (const line of diff) app.update(1, line);
  app.update(1, "end");
  let records = app.records();
  assert.equal(records.ok, true, records.message);
  assert.deepEqual(records.lines, shown, "round " + round);
  app.update(1, "reset");
  app.update(1, "paste");
  app.update(1, diff.join("\n") + "\nend\n");
  assert.deepEqual(app.records().lines, shown, "round " + round + " in one paste");

  // Each hunk reads back as pasted, and survives a snapshot.
  const k = 1 + rand(hunks.length);
  app.update(1, "hunk " + k);
  const view = app.records().lines;
  assert.deepEqual(view.slice(1, 2 + hunks[k - 1].body.length), [hunks[k - 1].header, ...hunks[k - 1].body].slice(0, 39));
  const snap = app.snapshot();
  app.update(1, "reset");
  app.restore(snap);
  assert.deepEqual(app.records().lines, view);
  tested++;
}

// A malformed paste keeps the previous diff.
app.update(1, "example");
const before = app.records().lines;
for (const bad of [["@@ -1,2 +1,2 @@", " a"], ["+loose"], ["@@ -a +1 @@"], ["nothing here"]]) {
  app.update(1, "paste");
  for (const line of bad) app.update(1, line);
  app.update(1, "end");
  const r = app.records();
  assert.equal(r.ok, false, bad.join(" | "));
  assert.deepEqual(r.lines, before);
}
// Challenge second pass: canonical button commands, one hint per round,
// stray words refused, and reset keeps the loaded diff.
app.update(1, "example");
const toolLines = app.records().lines;
app.update(1, "[PLAY]");
assert.equal(app.records().ok, true, app.records().message);
assert.ok(app.records().lines.some(line => line.startsWith("GOAL round 1/8")), app.records().lines.join(" | "));
assert.ok(app.records().buttons.includes("[Hint]"), app.records().buttons);
app.update(1, "HINT");
assert.equal(app.records().ok, true, app.records().message);
app.update(1, "hint");
assert.equal(app.records().ok, false, "second hint in a round is refused");
app.update(1, "hint extra");
assert.equal(app.records().ok, false, "stray words are refused");
app.update(1, "reset");
assert.equal(app.records().ok, true, app.records().message);
assert.ok(app.records().lines.some(line => line.startsWith("GOAL round 1/8")), "reset restarts the campaign");
app.update(1, "quit");
assert.deepEqual(app.records().lines, toolLines, "reset and quit keep the loaded diff");
// Debt from the hint, reset and quit survives into the next campaign,
// paste-state buttons are verbatim, and junk input is a loud ERROR.
app.update(1, "play");
assert.ok(app.records().lines.some(line => line.includes("Debt: 5 (grade cap B)")), app.records().lines.join(" | "));
app.update(1, "frobnicate");
assert.equal(app.records().ok, false);
assert.ok(app.records().message.startsWith("ERROR:"), app.records().message);
app.update(1, "quit");
app.update(1, "paste");
assert.ok(app.records().buttons.includes("[End]"), app.records().buttons);
app.update(1, "[Cancel]");
assert.deepEqual(app.records().lines, toolLines, "cancel keeps the loaded diff");
console.log("Verified", tested, "generated diffs, their hunks and restores");
