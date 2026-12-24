import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";

const traces = {
  "deck-delver": ["play 1", "end", "play 1"],
  "star-sector-bbs": ["callsign Star-Fox_7", "say Hello", "warp 2"],
  "chomper-maze": ["d", ".", "retry"],
};

for (const [name, commands] of Object.entries(traces)) {
  const bytes = readFileSync(new URL(
    `../../id/examples/roc-web-wasm/web/apps/${name}-web.wasm`, import.meta.url,
  ));
  for (const seed of [0n, 123n]) {
    const a = await WebWasmApp.instantiate(bytes, seed);
    const b = await WebWasmApp.instantiate(bytes, seed);
    const start = a.snapshot();
    for (const command of commands) {
      a.update(1, command);
      b.update(1, command);
    }
    const saved = a.snapshot();
    assert.notEqual(saved, start, name);
    assert.equal(b.snapshot(), saved, name);
    assert.equal(b.view(), a.view(), name);
    const records = a.recordsRaw();
    JSON.parse(records);
    assert.equal(b.recordsRaw(), records, name);
    b.reset(2n);
    b.restore(saved);
    assert.equal(b.snapshot(), saved, name);
    assert.equal(b.recordsRaw(), records, name);
    console.log("Replay and restore passed", name, seed);
  }
}
