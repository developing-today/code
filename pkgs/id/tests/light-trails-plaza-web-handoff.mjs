// Local stand-ins for two compiled hosts, not a multiplayer network soak.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { open } from "../examples/roc-web-wasm/test/continuation-fixtures.mjs";

const bytes = {
  plaza: await readFile(new URL("../apps/light-trails/program/light-trails.wasm", import.meta.url)),
  web: await readFile(new URL("../apps/light-trails/web/light-trails-web.wasm", import.meta.url)),
};
const capture = app => ({ snapshot: app.snapshot(), view: app.view(), records: app.records() });
const tests = [
  { riders: 2, split: 7, terminal: 15, winner: "draw", left: 0 },
  { riders: 2, split: 0, pending: "i", terminal: 11, winner: "A", left: 1 },
  { riders: 4, split: 6, terminal: 14, winner: "A", left: 1 },
];

for (const fixture of tests) {
  const source = await open(bytes, "plaza", 1);
  if (fixture.riders === 4) source.update(1, "players 4");
  const reset = capture(source);
  for (let i = 0; i < fixture.split; i++) source.update(0, "tick");
  if (fixture.pending) {
    const before = source.snapshot();
    source.update(1, fixture.pending);
    assert.notEqual(source.snapshot(), before, "queued turn is part of the save");
  }
  const checkpoint = capture(source);
  assert.equal(checkpoint.records.ticks, fixture.split);
  assert.equal(checkpoint.records.riders, fixture.riders);
  assert.equal(checkpoint.records.app_result.outcome, "in_progress");

  const web = await open(bytes, "web", 99);
  web.restore(checkpoint.snapshot);
  assert.deepEqual(capture(web), checkpoint);
  for (let tick = fixture.split + 1; tick <= fixture.terminal; tick++) {
    source.update(0, "tick");
    web.update(0, JSON.stringify({ cap: "time.tick", now: 100000 + tick * 277, interval: 100 }));
    const frame = capture(web);
    assert.deepEqual(frame, capture(source), "host deviation at tick " + tick);
    assert.equal(frame.records.ticks, tick);
    if (tick < fixture.terminal) assert.equal(frame.records.app_result.outcome, "in_progress");
  }
  const final = capture(web);
  assert.equal(final.records.app_result.outcome, fixture.winner);
  assert.equal(final.records.left, fixture.left);
  const reopened = await open(bytes, "plaza", 23);
  reopened.restore(final.snapshot);
  reopened.update(0, "tick");
  assert.deepEqual(capture(reopened), final);
  reopened.update(1, "reset");
  assert.deepEqual(capture(reopened), reset);
  console.log("LIGHT_TRAILS_CROSS_HOST_CASE_OK", fixture.riders, fixture.terminal, fixture.winner);
}
