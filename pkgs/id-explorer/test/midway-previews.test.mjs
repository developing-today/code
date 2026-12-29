import assert from "node:assert/strict";
import { test } from "node:test";
import { midway } from "../../id/examples/roc-web-wasm/web/midway.mjs";
import { routes } from "../../id/examples/roc-web-wasm/test/playthroughs.mjs";

// The release job runs this suite before compiling any games. Missing
// input would otherwise surface deep in the portable bundle as an
// unnamed, non-iterable tape.
test("oracle: every Midway game has exactly one nonempty preview route", () => {
  assert.deepEqual(routes.map(([id]) => id).sort(), [...midway.keys()].sort());
  for (const [id, tape] of routes) {
    // One letter a key, or a list when the game takes whole words.
    assert.ok(typeof tape === "string" || Array.isArray(tape) && tape.every(key => typeof key === "string" && key), id);
    assert.ok(tape.length > 0, id + " requires replay keys");
  }
});
