// Common Roc inputs and clock oracle for both continuation experiments,
// exercising Plaza ABI v1 (`../../roc-world/ABI.md`: `plaza_*` export
// aliasing, `plaza_init`, `participant == 0` ticks via `plaza_update`,
// and `plaza_wants` schedule intervals).
import assert from "node:assert/strict";
import { WebWasmApp, parseTickIntervals } from "../web/runtime.mjs";

const seats = [13, 82];
export const spectator = 99;

// Carry an uninterrupted expedition through 80 full winters. The first
// order must stay locked until the other seat commits, even across a cut.
export function* expedition(players = seats) {
  for (const player of players) yield [player, "p"];
  for (let year = 0; ; year++) {
    const first = year % 2;
    yield [players[first], "r"];
    yield [spectator, "x"];
    yield [players[1 - first], "r"];
    for (let day = 0; day < 48; day++) yield [0, "tick"];
  }
}

// Alternate owners between matches. Only a placement advances the turn.
// Both winning tapes also have a single-player oracle in midway.mjs.
export function* board(keys, players = seats) {
  for (let match = 0; ; match++) {
    let turn = match % 2;
    yield [players[turn], "p"];
    yield [players[1 - turn], "p"];
    yield [spectator, "x"];
    for (const key of keys) {
      yield [players[turn], key];
      if (key === "x" || key === "z") turn = 1 - turn;
    }
    yield [players[0], "reset"];
  }
}

export async function open(bytes, host, seed) {
  if (host === "web") return WebWasmApp.instantiate(bytes.web, seed);
  // Adapt the common game calls in the same way as the Midway replay.
  const { instance } = await WebAssembly.instantiate(bytes.plaza, {});
  const ex = Object.fromEntries(Object.entries(instance.exports)
    .map(([name, value]) => [name.replace(/^plaza_/, "web_"), value]));
  return new WebWasmApp(ex, ex.web_init(BigInt(seed)));
}

export function checkExpedition(app, index, record, players = seats) {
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
  assert.equal(record.moss.owner, String(players[0]));
  assert.equal(record.iris.owner, String(players[1]));
  assert.deepEqual(parseTickIntervals(app.wants()), offset >= 3 ? [1000] : []);
}
