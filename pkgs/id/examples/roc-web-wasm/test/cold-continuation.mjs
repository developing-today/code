// Usage: node examples/roc-web-wasm/test/cold-continuation.mjs (no arguments).
// Oracle: a continuous guest, known results and the independent clock/seat
// checks below. The resumed side receives only the checkpoint and later inputs.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp, parseTickIntervals } from "../web/runtime.mjs";

if (process.argv.length !== 2) {
  console.error("Unexpected argument: " + process.argv[2]);
  process.exit(2);
}

const events = 4096;
const seats = [13, 82];
const spectator = 99;

// Carry an uninterrupted expedition through 80 full winters. The first
// order must stay locked until the other seat commits, even across a cut.
function* expedition() {
  for (const player of seats) yield [player, "p"];
  for (let year = 0; ; year++) {
    const first = year % 2;
    yield [seats[first], "r"];
    yield [spectator, "x"];
    yield [seats[1 - first], "r"];
    for (let day = 0; day < 48; day++) yield [0, "tick"];
  }
}

// Alternate owners between matches. Only a placement advances the turn.
// Both winning tapes also have a single-player oracle in midway.mjs.
function* board(keys) {
  for (let match = 0; ; match++) {
    let turn = match % 2;
    yield [seats[turn], "p"];
    yield [seats[1 - turn], "p"];
    yield [spectator, "x"];
    for (const key of keys) {
      yield [seats[turn], key];
      if (key === "x" || key === "z") turn = 1 - turn;
    }
    yield [seats[0], "reset"];
  }
}

function* valley() {
  while (true) {
    for (const key of "xsssdxaassxddddsx" + "z".repeat(11)) yield [1, key];
    yield [1, "reset"];
  }
}

const cases = [
  ["loomdeep", expedition(), "in_progress", {}],
  ["tide-lines", board("xsxwddxsxwxsxwddx"), "X", { plays: 7 }],
  ["glass-orchard", board("xzdxzsxzdxzsxzdxz"), "B", { plays: 12, blue_score: 18 }],
  ["delta-works", valley(), "irrigated", { turn: 15, ponds: 2 }],
];

async function open(bytes, host, seed) {
  if (host === "web") return WebWasmApp.instantiate(bytes.web, seed);
  // Adapt the common game calls in the same way as the Midway replay.
  const { instance } = await WebAssembly.instantiate(bytes.plaza, {});
  const ex = Object.fromEntries(Object.entries(instance.exports)
    .map(([name, value]) => [name.replace(/^plaza_/, "web_"), value]));
  return new WebWasmApp(ex, ex.web_init(BigInt(seed)));
}

function compare(app, reference, snapshot, where) {
  assert.equal(reference.snapshot(), snapshot, where + " reference snapshot");
  assert.equal(app.snapshot(), snapshot, where + " resumed snapshot");
  assert.equal(app.view(), reference.view(), where + " view");
  assert.equal(app.recordsRaw(), reference.recordsRaw(), where + " records");
  assert.equal(app.wantsRaw(), reference.wantsRaw(), where + " subscriptions");
}

function checkExpedition(app, index, record) {
  // Two joins, then one 51-event cycle per year (3 orders, 48 pulses).
  const elapsed = index - 2;
  const offset = elapsed % 51;
  const year = Math.floor(elapsed / 51);
  assert.equal(record.day, 48 * year + Math.max(0, offset - 3));
  assert.equal(record.year, year + 1);
  assert.equal(record.app_result.outcome, "in_progress");
  const waiting = offset === 1 || offset === 2;
  assert.equal(record.moss.ready, waiting && year % 2 === 0 ? 48 : 0);
  assert.equal(record.iris.ready, waiting && year % 2 === 1 ? 48 : 0);
  assert.equal(record.moss.owner, String(seats[0]));
  assert.equal(record.iris.owner, String(seats[1]));
  assert.deepEqual(parseTickIntervals(app.wants()), offset >= 3 ? [1000] : []);
}

function stats(samples) {
  samples.sort((a, b) => a - b);
  const percentile = p => Number(samples[Math.ceil(p * samples.length) - 1].toFixed(5));
  return { count: samples.length, p50_ms: percentile(.5), p95_ms: percentile(.95) };
}

async function verify(id, inputs, outcome, fields) {
  const path = file => new URL("../../../apps/" + id + "/" + file, import.meta.url);
  const bytes = {
    web: await readFile(path("web/" + id + "-web.wasm")),
    plaza: await readFile(path("program/" + id + ".wasm")),
  };
  const reference = await open(bytes, "web", 0);
  let host = "plaza";
  let app = await open(bytes, host, 0);
  let previous = app.snapshot();
  compare(app, reference, previous, id + " initial");
  const cuts = new Set([1, 2, 3, 5, 6, 52, 53, 255, 256, 257, 4095]);
  for (let n = 512; n < events; n += 256) cuts.add(n);
  const timings = { web: [], plaza: [] };
  const restores = { web: [], plaza: [] };
  let completed = 0, changed = 0, maxSave = 0, maxLinear = 0;
  for (let n = 1; n <= events; n++) {
    const [player, key] = inputs.next().value;
    const where = id + " " + host + " event " + n + " (" + player + ", " + key + ")";
    if (key === "reset") {
      const final = app.records();
      assert.equal(final.app_result.outcome, outcome, where);
      for (const [k, v] of Object.entries(fields)) assert.equal(final[k], v, where + " " + k);
      completed++;
    }
    reference.update(player, key);
    const start = performance.now();
    app.update(player, key);
    timings[host].push(performance.now() - start);
    const save = app.snapshot();
    if (player === spectator) assert.equal(save, previous, where + " spectator changed play");
    if (save !== previous) changed++;
    previous = save;
    compare(app, reference, save, where);
    if (id === "loomdeep" && n >= 2) checkExpedition(app, n, app.records());
    maxSave = Math.max(maxSave, Buffer.byteLength(save));
    maxLinear = Math.max(maxLinear, app.ex.memory.buffer.byteLength);
    if (cuts.has(n)) {
      host = host === "web" ? "plaza" : "web";
      const cold = performance.now();
      const next = await open(bytes, host, 91);
      next.restore(save);
      restores[host].push(performance.now() - cold);
      assert.notEqual(next.ex.memory, app.ex.memory);
      compare(next, reference, save, where + " restored on " + host);
      app = next;
    }
  }
  assert.ok(changed > events / 2, id + " did not exercise enough transitions");
  if (id !== "loomdeep") assert.ok(completed >= 100, id + " too few completed games");
  assert.ok(maxSave < 2048, id + " exceeded the Midway snapshot budget");
  console.log(JSON.stringify({
    id, events, changed, completed, day: app.records().day, maxSave, maxLinear,
    update: { web: stats(timings.web), plaza: stats(timings.plaza) },
    instantiateAndRestore: { web: stats(restores.web), plaza: stats(restores.plaza) },
  }));
}

console.log(process.version, process.platform, process.arch);
for (const game of cases) await verify(...game);
