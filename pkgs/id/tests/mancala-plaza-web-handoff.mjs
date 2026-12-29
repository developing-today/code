// Verify already shipped game tapes after a cold cross-ABI restore.
// No live browser, server, network synchronization, or persistent user data.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { open } from "../examples/roc-web-wasm/test/continuation-fixtures.mjs";

const bytes = {
  plaza: await readFile(new URL("../apps/mancala/program/mancala.wasm", import.meta.url)),
  web: await readFile(new URL("../apps/mancala/web/mancala-web.wasm", import.meta.url)),
};
const cases = [
  ["441364534551623316314114351662264431", "X", [26, 22]],
  ["1125243521446455634114642651123346456", "O", [13, 35]],
  ["6434212553335223411645163135344662635", "draw", [24, 24]],
];
const capture = app => ({ snapshot: app.snapshot(), view: app.view(), records: app.records() });

for (const [tape, outcome, stores] of cases) {
  const source = await open(bytes, "plaza", 1);
  const initial = capture(source);
  const cut = Math.floor(tape.length / 2);
  for (let i = 0; i < cut; i++) source.update(1, tape[i]);
  const checkpoint = capture(source);
  assert.equal(checkpoint.records.plays, cut);
  assert.equal(checkpoint.records.app_result.outcome, "in_progress");

  const web = await open(bytes, "web", 2);
  web.restore(checkpoint.snapshot);
  assert.deepEqual(capture(web), checkpoint);
  for (let i = cut; i < tape.length; i++) {
    source.update(1, tape[i]);
    web.update(1, tape[i]);
    const current = capture(web);
    assert.deepEqual(current, capture(source), outcome + " at move " + (i + 1));
    assert.equal(current.records.plays, i + 1);
    assert.equal(current.records.pits.reduce((total, count) => total + count, 0), 48);
    if (i + 1 < tape.length) assert.equal(current.records.app_result.outcome, "in_progress");
  }
  const final = capture(web);
  assert.equal(final.records.turn, "-");
  assert.equal(final.records.app_result.outcome, outcome);
  assert.deepEqual([final.records.pits[6], final.records.pits[13]], stores);
  const reopened = await open(bytes, "plaza", 3);
  reopened.restore(final.snapshot);
  reopened.update(1, "1");
  assert.deepEqual(capture(reopened), final);
  reopened.update(1, "reset");
  assert.deepEqual(capture(reopened), initial);
  console.log("MANCALA_CROSS_HOST_CASE_OK", outcome, tape.length, ...stores);
}
