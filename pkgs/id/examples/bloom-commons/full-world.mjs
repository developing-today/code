// Usage in the ID starter toolchain after building rules.wasm:
// node full-world.mjs
// Run on demand, outside the normal deploy. Synthetic guests, in-memory
// Miniflare storage, no network destination or production bindings.
// Exercises the compiled `rules.wasm` guest built for Plaza guest ABI v1
// (`../roc-world/ABI.md`, `../roc-world/platform.roc`: linear `memory` +
// the 16 `plaza_*` exports, `plaza_abi_version() -> 1`).
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

if (process.argv.length !== 2) throw Error("usage: node full-world.mjs");
const explorer = new URL("../../../id-explorer/", import.meta.url);
const require = createRequire(new URL("package.json", explorer));
const { build } = require("esbuild");
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");

// Use the public request router, the same subclass binding as the release,
// and the real guest. Do not fall back to the JavaScript reference rules.
const { outputFiles } = await build({
  stdin: {
    resolveDir: fileURLToPath(explorer),
    contents: `
      import launchpad, { PublicLaunchpad as Catalog } from "./src/public.ts";
      import garden from "./rules.wasm";
      export class PublicLaunchpad extends Catalog { gardenModule = garden; }
      export default launchpad;
    `,
  },
  format: "esm", bundle: true, write: false,
  external: ["cloudflare:*", "node:*", "./rules.wasm"],
});
const options = {
  workers: [{
    name: "full-world",
    modules: [
      { type: "ESModule", path: "worker.mjs", contents: outputFiles[0].text },
      { type: "CompiledWasm", path: "rules.wasm", contents: await readFile(new URL("rules.wasm", import.meta.url)) },
    ],
    compatibilityDate: "2026-10-01",
    compatibilityFlags: ["nodejs_compat"],
    durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
  }],
};
const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
const origin = "https://garden.test";
const players = Array.from({ length: 1024 }, (_, i) => i);
const plotSize = 1024;
const total = players.length * plotSize;

async function request(player, data, query = "") {
  const response = await mf.dispatchFetch(origin + "/try/garden/api" + query, data ? {
    method: "POST",
    headers: {
      origin,
      "content-type": "application/json",
      "cf-connecting-ip": "2001:db8:1::" + (player + 1).toString(16),
    },
    body: JSON.stringify(data),
  } : {});
  if (!response.ok) throw Error(response.status + " " + await response.text());
  return response.json();
}

async function exercise(label, concurrency, act) {
  const elapsed = [], start = performance.now();
  let next = 0;
  await Promise.all(Array.from({ length: concurrency }, async () => {
    while (next < players.length) {
      const id = players[next++];
      await act(id, async data => {
        const sent = performance.now();
        const result = await request(id, data);
        elapsed.push(performance.now() - sent);
        assert.equal(result.guest, true);
        return result;
      });
    }
  }));
  elapsed.sort((a, b) => a - b);
  const ms = n => Math.round(n * 10) / 10;
  console.log(label, JSON.stringify({
    players: next, concurrency, requests: elapsed.length, wallMs: ms(performance.now() - start),
    p50Ms: ms(elapsed[Math.floor(elapsed.length * 0.50)]),
    p95Ms: ms(elapsed[Math.floor(elapsed.length * 0.95)]), maxMs: ms(elapsed.at(-1)),
  }));
}

try {
  await exercise("Distributed planting", 64, async (plot, send) => {
    for (let i = 0; i < plotSize; i += 24) {
      const length = Math.min(24, plotSize - i);
      const moves = Array.from({ length }, (_, j) => [i + j, 1 + (i + j) % 4]);
      const row = await send({ plot, moves });
      assert.equal(row.changed, length);
      assert.equal(row.revision, i + length);
      if (row.revision === plotSize) assert.equal(row.cells, "1234".repeat(256));
    }
  });

  // Avoid reusing cached plot reads. Every contender waters and collects
  // the same flower, then retries once. Exactly one request should score.
  // Do not start a same-day test immediately before UTC rollover.
  const untilTomorrow = 86400000 - Date.now() % 86400000;
  if (untilTomorrow < 30000) await new Promise(resolve => setTimeout(resolve, untilTomorrow + 100));
  const { day } = await request(0, null, "?plot=0");
  let changes = 0, winners = 0;
  await exercise("One contested flower", players.length, async (_, send) => {
    const batch = { plot: 0, day, moves: [[0, 5], [0, 6]] };
    const row = await send(batch);
    assert.equal(row.revision, plotSize + 2);
    changes += row.changed;
    winners += row.collected;
    const retry = await send(batch);
    assert.equal(retry.collected, 0);
    assert.equal(retry.changed, 0);
  });
  assert.deepEqual([changes, winners], [2, 1]);
  const map = await request(0);
  assert.deepEqual([map.planted, map.bloomed, map.nectar], [total, 1, 1]);
  assert.equal(map.plots.length, players.length);
  for (const i of players)
    assert.deepEqual(map.plots[i], i ? [plotSize, 0, 0] : [plotSize, 1, 1]);
  console.log("Verified", total, "seeds across", players.length, "plots and exactly one harvest");
} finally {
  await mf.dispose();
}
