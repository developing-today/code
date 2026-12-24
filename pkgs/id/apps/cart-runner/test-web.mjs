// Usage: node pkgs/id/apps/cart-runner/test-web.mjs after building the web target.
// Verifies the real Cart Runner WASM module: deterministic replay, checkpoint
// resume, replay-hash tamper rejection, jump/slide/tick physics, best score,
// wants subscription, and id.backup/v2 records.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/cart-runner-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);

const script = ["tick", "tick", "jump", "tick", "tick", "tick", "tick", "slide", "tick", "tick"];

app.reset(42);
assert.equal(app.wants().subscribe?.[0], "time.tick:120");
for (const ev of script) app.update(1, ev);
const snap1 = app.snapshot();
const rec1 = app.records();
assert.equal(rec1.ticks, 8);
assert.equal(rec1.score, 8);
assert.equal(rec1.app_result.app_id, "cart-runner");
assert.equal(rec1.app_result.result_kind, "score");
assert.equal(rec1.backup_manifest.schema, "id.backup/v2");
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// Replaying same seed + inputs produces identical snapshot.
app.reset(42);
for (const ev of script) app.update(1, ev);
assert.equal(app.snapshot(), snap1);

// Checkpoint resume matches direct execution.
app.reset(77);
for (const ev of script.slice(0, 5)) app.update(1, ev);
const checkpoint = app.snapshot();
for (const ev of script.slice(5)) app.update(1, ev);
const direct = app.snapshot();

const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(checkpoint);
for (const ev of script.slice(5)) resumed.update(1, ev);
assert.equal(resumed.snapshot(), direct);

// Tampered replay hash, missing/empty hash, and out-of-bounds fields reset safely to seed 0.
app.reset(0);
const init0Snap = app.snapshot();

const U64_MASK = (1n << 64n) - 1n;
const u64 = (v) => BigInt.asUintN(64, v);
const rngStep = (state) => {
  const s = state === 0n ? 88172645463325252n : state;
  const a = s ^ ((s << 13n) & U64_MASK);
  const b = a ^ (a >> 7n);
  return u64(b ^ ((b << 17n) & U64_MASK));
};
const computeHash = (m) => {
  const h0 = rngStep(m.seed ^ 11400714819323198485n);
  const h1 = rngStep(h0 ^ m.rng);
  const h2Mix = u64(m.ticks * 17n + m.score * 31n + m.coins * 53n);
  const h2 = rngStep(h1 ^ h2Mix);
  const h3Mix = u64(u64(m.player_y + 16n) * 7n + u64(m.velocity_y + 16n) * 11n);
  const h3 = rngStep(h2 ^ h3Mix);
  const h4Mix = u64(u64(m.obstacle_x + 32n) * 13n + m.obstacle_height * 19n + m.slide_ticks * 23n);
  const h4 = rngStep(h3 ^ h4Mix);
  const h5Mix = u64(u64(m.pickup_x + 32n) * 29n + m.pickup_kind * 37n + m.boost_ticks * 41n + m.best_score * 43n);
  const h5 = rngStep(h4 ^ h5Mix);
  const h6 = rngStep(h5 ^ u64(u64(m.pickup_y + 16n) * 47n));
  let acc = h6;
  for (const byte of Buffer.from(m.phase, "utf8")) acc = rngStep(acc ^ BigInt(byte));
  return acc.toString();
};
const makeSignedV1 = (fields) => {
  const m = {
    seed: 42n,
    rng: 10021416941527320954n,
    ticks: 0n,
    player_y: 0n,
    velocity_y: 0n,
    slide_ticks: 0n,
    obstacle_x: 18n,
    obstacle_height: 2n,
    pickup_x: 13n,
    pickup_y: 0n,
    pickup_kind: 2n,
    coins: 0n,
    boost_ticks: 0n,
    score: 0n,
    best_score: 0n,
    phase: "playing",
    ...fields,
  };
  const h = computeHash(m);
  return `{"v":1,"seed":${m.seed},"rng":${m.rng},"ticks":${m.ticks},"player_y":${m.player_y},"velocity_y":${m.velocity_y},"slide_ticks":${m.slide_ticks},"obstacle_x":${m.obstacle_x},"obstacle_height":${m.obstacle_height},"pickup_x":${m.pickup_x},"pickup_y":${m.pickup_y},"pickup_kind":${m.pickup_kind},"coins":${m.coins},"boost_ticks":${m.boost_ticks},"score":${m.score},"best_score":${m.best_score},"phase":${JSON.stringify(m.phase)},"h":${JSON.stringify(h)}}`;
};

// Sanity-check JS hash oracle matches real WASM snapshot(42).
app.reset(42);
const snap42 = app.snapshot();
assert.equal(makeSignedV1({}), snap42);

// Mutating pickup_y while keeping original "h" must be rejected and reset to init(0).
const mutatedPickupY = snap42.replace('"pickup_y":0', '"pickup_y":2');
assert.notEqual(mutatedPickupY, snap42);

for (const bad of [
  '{"v":1,"seed":42,"rng":1,"ticks":10,"score":99,"h":"0","phase":"playing"}',
  '{"v":1,"seed":42,"rng":1,"ticks":99,"score":99,"phase":"playing"}',
  '{"v":1,"seed":42,"rng":1,"ticks":99,"score":99,"phase":"playing","h":""}',
  '{"v":1,"player_y":100}',
  '{"v":1,"player_y":16,"h":"0"}',
  '{"v":1,"pickup_y":16,"h":"0"}',
  '{"v":1,"coins":18446744073709551615}',
  '{"v":1,"ticks":18446744073709551615,"h":"0"}',
  '{"v":1,"obstacle_x":-33,"h":"0"}',
  '{"v":1,"obstacle_x":9223372036854775807,"h":"0"}',
  '{"v":1,"obstacle_x":-9223372036854775808,"h":"0"}',
  '{"v":1,"pickup_x":-33,"h":"0"}',
  '{"v":1,"pickup_x":9223372036854775807,"h":"0"}',
  '{"v":1,"pickup_x":-9223372036854775808,"h":"0"}',
  '{"v":1,"velocity_y":-17,"h":"0"}',
  '{"v":1,"velocity_y":9223372036854775807,"h":"0"}',
  '{"v":1,"slide_ticks":18446744073709551615,"h":"0"}',
  '{"v":1,"boost_ticks":18446744073709551615,"h":"0"}',
  '{"v":1,"obstacle_height":18446744073709551615,"h":"0"}',
  '{"v":1,"pickup_kind":18446744073709551615,"h":"0"}',
  makeSignedV1({ ticks: 1000000000000n }),
  makeSignedV1({ obstacle_x: 1000000000000n }),
  makeSignedV1({ pickup_x: 1000000000000n }),
  mutatedPickupY,
]) {
  resumed.restore(bad);
  assert.equal(resumed.snapshot(), init0Snap, `expected reset to init(0) for ${bad}`);
  assert.equal(resumed.records().ticks, 0);
  assert.equal(resumed.records().coins, 0);
  assert.equal(resumed.records().phase, "playing");
  assert.ok(resumed.view().includes("CART"));
  resumed.update(1, "tick");
  assert.equal(resumed.records().ticks, 1);
}

// Re-run script on app so reset check below verifies best_score >= 8.
app.reset(42);
for (const ev of script) app.update(1, ev);

// Reset preserves best_score.
app.update(1, "reset");
assert.equal(app.records().ticks, 0);
assert.ok(app.records().best_score >= 8);

console.log("cart-runner web WASM verified: replay, checkpoint, tamper guard, best score, and id.backup/v2");
