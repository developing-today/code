// Usage: node test/garden-roc.mjs (after examples/bloom-commons/build.sh).
// No arguments. Read the real Roc artifact and use disposable SQLite only.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { gardenShard, tendPlot } from "../src/garden.mjs";
import { catalogDb } from "./catalog-db.mjs";

if (process.argv.length !== 2) throw new Error("usage: node test/garden-roc.mjs");
const bytes = await readFile(new URL("../../id/examples/bloom-commons/rules.wasm", import.meta.url));
const module = await WebAssembly.compile(bytes);
const { exports: ex } = new WebAssembly.Instance(module);
const guest = new WebWasmApp(ex, ex.web_init(0n));
const zeros = "0".repeat(1023);
const fresh = (cell, flag) => {
  const planted = Number(cell > 0), bloomed = Number(cell > 4);
  return { plot: 0, cells: zeros + cell, harvested: zeros + flag,
    day: "2026-12-12", planted, bloomed, nectar: flag, revision: planted + bloomed + flag };
};

// Oracle: the Roc command path, its complete release table, and the
// independent JS reference agree for every encoding, tool and replay.
for (let tile = 0; tile < 18; tile++) {
  for (let tool = 1; tool <= 6; tool++) {
    const row = fresh(tile % 9, Math.floor(tile / 9)), moves = [[1023, tool]];
    const expected = tendPlot(row, moves);
    const actual = tendPlot(row, moves, module);
    assert.deepEqual(actual, expected);
    guest.reset(BigInt(tile));
    guest.update(1, String(tool));
    const encoded = Number(actual.cells.at(-1)) + 9 * Number(actual.harvested.at(-1));
    assert.equal(guest.snapshot(), String(encoded));
    guest.restore(guest.snapshot());
    guest.update(1, String(tool));
    assert.equal(guest.snapshot(), String(encoded));
    assert.equal(tendPlot(actual, moves, module).changed, 0);
  }
}
assert.throws(() => tendPlot(fresh(0,0), [[0,1]], {}), TypeError);

// Oracle: genuinely compiled rules flow through the transactional SQL
// shard. No second write or collection can arise from a duplicate batch.
const db = catalogDb();
try {
  const url = "https://garden.test/try/garden/api";
  const read = async () => (await gardenShard(new Request(url + "?plot=5"), db, null, module)).json();
  const row = await read();
  const moves = Array.from({ length: 8 }, (_, i) => [[i, i % 4 + 1], [i, 5], [i, 6]]).flat();
  const post = async () => (await gardenShard(new Request(url, {
    method: "POST", body: JSON.stringify({ plot: 5, moves, day: row.day }),
  }), db, null, module)).json();
  const first = await post();
  assert.deepEqual([first.planted, first.bloomed, first.nectar, first.changed], [8, 8, 8, 24]);
  assert.equal((await post()).changed, 0);
  const saved = await read();
  assert.equal(saved.cells.slice(0, 8), "56785678");
  assert.equal(saved.harvested.slice(0, 8), "11111111");
  assert.equal(saved.revision, 24);
} finally {
  db.close();
}
console.log("Bloom Commons 108 Roc transitions, snapshot round trips, SQL batch and retries OK", bytes.length, "bytes");
