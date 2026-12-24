import test from "node:test";
import assert from "node:assert/strict";
import { midway } from "../../id/examples/roc-web-wasm/web/midway.mjs";
import { routes } from "../../id/examples/roc-web-wasm/test/playthroughs.mjs";
import { plays } from "../legacy-plays.mjs";

// Oracle: every game included in the portable preview build has a replay tape
// that the shared replayKeys iterator can consume.
test("every portable preview game has an iterable replay tape",()=>{
  const tapes = new Map(routes.map(([id,tape])=>[id,tape]));
  const ids = new Set([...midway.keys(),...Object.keys(plays)]);
  for (const id of ids) {
    const tape = tapes.get(id) ?? plays[id];
    assert.ok(tape && typeof tape[Symbol.iterator] === "function",
      `${id} is included in the portable preview but has no iterable replay tape`);
  }
});
