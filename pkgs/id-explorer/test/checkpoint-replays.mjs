// Two exact failing traces from Launchpad 52301545448. Keep the event
// channels and inputs fixed even when the app's semantic view changes.
// Run against our freshly compiled shard before handing it to the release.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";

const traces = new Map([
  ["dice-notation-lab", {
    seed: 1766560015838n,
    events: [[2,"kind"],[1,"history"],[2,"text"],[1,"text"],[2,"attrs"],[1,"retry"],[1,"version"],
      [2,"attrs"],[2,"hint"],[1," "],[1,"hint"],[1,"lab"],[2,"page"],[1,"page"],[1,"play"],
      [1,"end"],[2,"r"],[1,"document"],[1,"records"],[1,"attrs"]],
    continueWith: ["4d6", "roll", "lab", "play"],
  }],
  ["laundry-symbols", {
    seed: 1766560007919n,
    events: [[1,"fire"],[1,"-1"],[1,"ironhigh"],[1,"history"],[1,"compare"],[1,"wash40"],
      [1,"99999999999999999999"],[1,"level"],[1,"Enter"],[1,"help"],[1,"back"],[1,"alert"],
      [1,"play"],[2,"help"],[1,"deal"],[2,"document"],[1," "],[2,"title"],[1,"back"],[1,"d"]],
    continueWith: ["1", "restart", "hint", "quit", "play", "2"],
  }],
]);

export async function checkSavedGames(directory, names) {
  let checked = 0;
  for (const name of names) {
    const trace = traces.get(name);
    if (!trace) continue;
    const bytes = await readFile(join(directory, name + "-web.wasm"));
    const module = await WebAssembly.compile(bytes);
    const live = await WebWasmApp.fromModule(module, trace.seed);
    for (const [channel, text] of trace.events) live.update(channel, text);
    let step = trace.events.length;
    for (const action of [...trace.continueWith, null]) {
      const saved = live.snapshot();
      const label = name + " at step " + step + " with seed " + trace.seed;
      assert.ok(saved && saved !== "{}", label + " must have a save");
      const restored = await WebWasmApp.fromModule(module, 1n);
      restored.restore(saved);
      assert.equal(restored.snapshot(), saved, label + " must restore exactly");
      assert.equal(restored.recordsRaw(), live.recordsRaw(), label + " must retain its records");
      checked++;
      if (action === null) break;
      live.update(1, action);
      restored.update(1, action);
      assert.equal(restored.snapshot(), live.snapshot(), label + " must continue identically after " + action);
      assert.equal(restored.recordsRaw(), live.recordsRaw(), label + " must keep the next result after " + action);
      step++;
    }
  }
  return checked;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [, , directory, ...names] = process.argv;
  if (!directory || !names.length) throw Error("Supply the module directory and the shard's app IDs");
  const count = await checkSavedGames(directory, names);
  if (count) console.log("Verified", count, "saved games and their continuations");
}
