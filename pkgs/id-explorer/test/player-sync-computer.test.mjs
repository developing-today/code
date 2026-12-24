import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";

const playerSrc = fs.readFileSync(
  path.resolve(import.meta.dirname, "../player/player.mjs"),
  "utf8",
);
const match = playerSrc.match(/function syncComputer\(\) \{[\s\S]*?\n\}/);
assert.ok(match, "syncComputer() not found in player.mjs");
const fnSource = match[0];

function makeHarness(overrides = {}) {
  const timers = [];
  const cleared = [];
  const inputs = [];
  const statusEl = { textContent: "" };
  const state = {
    game: { playhouse: true },
    paused: false,
    locked: false,
    pair: { live: false },
    restoring: false,
    replayActive: false,
    browsing: false,
    document: { hidden: false },
    cpu: true,
    snapshotVal: "s1",
    ...overrides,
  };
  const ctx = {
    cpuTimer: 1,
    get game() { return state.game; },
    get paused() { return state.paused; },
    get locked() { return state.locked; },
    get pair() { return state.pair; },
    get restoring() { return state.restoring; },
    get replayActive() { return state.replayActive; },
    get browsing() { return state.browsing; },
    get document() { return state.document; },
    app: {
      records: () => ({ cpu: state.cpu }),
      snapshot: () => state.snapshotVal,
    },
    input: (key) => {
      inputs.push(key);
      state.snapshotVal = "s2";
    },
    $: () => statusEl,
    clearTimeout: (id) => cleared.push(id),
    setTimeout: (fn, ms) => {
      const id = timers.length + 10;
      timers.push({ id, fn, ms });
      return id;
    },
  };
  vm.createContext(ctx);
  vm.runInContext(fnSource, ctx);
  return { state, timers, cleared, inputs, statusEl, run: () => vm.runInContext("syncComputer()", ctx) };
}

const GUARD_MUTATIONS = [
  ["!game.playhouse", (s) => { s.game = { playhouse: false }; }],
  ["paused", (s) => { s.paused = true; }],
  ["locked", (s) => { s.locked = true; }],
  ["pair.live", (s) => { s.pair = { live: true }; }],
  ["restoring", (s) => { s.restoring = true; }],
  ["replayActive", (s) => { s.replayActive = true; }],
  ["browsing", (s) => { s.browsing = true; }],
  ["document.hidden", (s) => { s.document = { hidden: true }; }],
  ["!cpu", (s) => { s.cpu = false; }],
];

test("syncComputer refuses to schedule or fire when any session guard is active (#28140)", () => {
  for (const [label, mutate] of GUARD_MUTATIONS) {
    // Up-front guard blocks scheduling
    const h1 = makeHarness();
    mutate(h1.state);
    h1.run();
    assert.equal(h1.timers.length, 0, `${label} must block scheduling`);
    assert.equal(h1.inputs.length, 0, `${label} must not call input`);

    // Guard becoming true before timer fires blocks execution inside setTimeout
    const h2 = makeHarness();
    h2.run();
    assert.equal(h2.timers.length, 1, `${label} baseline should schedule`);
    assert.equal(h2.timers[0].ms, 480);
    mutate(h2.state);
    h2.timers[0].fn();
    assert.equal(h2.inputs.length, 0, `${label} must block delayed computer move`);
  }

  // Happy path schedules and executes one computer move
  const ok = makeHarness();
  ok.run();
  assert.equal(ok.timers.length, 1);
  ok.timers[0].fn();
  assert.deepEqual(ok.inputs, ["c"]);
});
