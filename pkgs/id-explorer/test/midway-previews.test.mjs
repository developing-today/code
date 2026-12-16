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
    assert.ok(typeof tape === "string" && tape.length > 0, id + " requires replay keys");
  }
});
