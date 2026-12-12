// Usage: node midway.mjs (after building all three Midway targets).
// Oracles: complete, hand-authored games, cross-host state equality and
// snapshot idempotence over a repeatable input stream. '.' advances time.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { WebWasmApp, parseTickIntervals } from "../web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument " + process.argv[2]);

const bends = Array.from({length:32}, (_, i) =>
  (i < 4 || i >= 28 ? "d" : i >= 12 && i < 20 ? "a" : i % 16 === 9 ? "x" : "") + "."
).join("");
import { midway } from "../web/midway.mjs";
const routes = [
  ["loomdeep", "tfzzzz", "draw", {day:48}],
  ["night-ferryman", "xxwwwwwwdddddxssssssaaa.xxwwawwwwddddxss.ssssaaaaaaxwwwwwwdddx".replace(/[a-z]/g,(letter)=>letter+"."), "rescued", {ticks:62, rescued:5, trips:1}],
  ["dockyard-dash", "wx"+".".repeat(17), "A", {ticks:17, a:14, b:13, a_hits:4, b_hits:4}],
  ["glass-orchard", "xzdxzsxzdxzsxzdxz", "B", {plays:12, amber_score:2, blue_score:18}],
  ["delta-works", "xsssdxaassxddddsx"+"z".repeat(11), "irrigated", {turn:15, works:4, ponds:2}],
  ["tidal-abbey", "ddwwxssddwwddddss"+"wwssssddddxwwwwddddss"+"wwddddddxaassssddwwdd", "won", {room:3, bells:3, pearls:3, turns:59}],
  ["cistern-keep", "dxsxaxwzxdxzxsxzxaxzxwxzxdxzxsxzxaxzzzzz", "survived", {night:12, rain:48, spilled:0, drawn:60}],
  ["switchback", "w"+bends.repeat(2), "finished", {stars:15, row:64}],
  ["faultline", "d".repeat(12)+"ssss"+"a".repeat(11)+"ssssawwwwwwww", "rescued", {saved:3, turns:40}],
  ["lantern-karts", "wi"+".".repeat(45), "draw", {a:72, b:72}],
  ["drift-salvage", "d........x.s....x.a........x.w....x.", "docked", {cargo:4, fuel:16}],
  ["emberhold", "xxdddxxfbwxaaaxxsxaaxxfbfbawawdwpp", "survived", {day:24}],
  ["bellhop-peak", "x....".repeat(3)+"ax..s..aw...s.", "won", {bells:5}],
  ["prism-quay", "xwwx"+"xssdddddxwwwx"+"xwwxdddxssssxaaaaaxwwwx"+"xssxddddddwwwwxaaaasssxdddddwwx", "won", {flips:16}],
  ["cairn", "zsxwxsxwdxsaxwdxsxwxsxwdxsax", "X", {x_score:11, o_score:8}],
  ["tide-lines", "xsxwddxsxwxsxwddx", "X", {plays:7}],
];

// Plaza and web use the same pointer and length convention for the game
// calls below. Adapt export names so the byte handling stays identical.
async function worldModule(bytes) {
  const {instance} = await WebAssembly.instantiate(bytes, {});
  const ex = Object.fromEntries(Object.entries(instance.exports)
    .map(([name, value]) => [name.replace(/^plaza_/, "web_"), value]));
  return new WebWasmApp(ex, ex.web_init(0n));
}

async function verify([id, tape, expected, fields]) {
  const path = name => new URL("../../../apps/"+id+"/"+name, import.meta.url);
  const wasm = await readFile(path("web/"+id+"-web.wasm"));
  const web = await WebWasmApp.instantiate(wasm);
  const world = await worldModule(await readFile(path("program/"+id+".wasm")));
  const initial = web.snapshot();
  assert.ok(web.view().trim());
  assert.equal(web.records().app_result.app_id,id);
  assert.equal(web.view(),world.view());
  const lines = [];
  for (const key of tape) {
    if (key === ".") {
      const [interval] = parseTickIntervals(web.wants());
      assert.ok(interval, id+" must have an active clock");
      web.sendHostEvent({cap:"time.tick",interval,now:lines.length*interval});
      world.update(1,"tick");
      lines.push("tick");
    } else {
      web.update(1,key);
      world.update(1,key);
      lines.push(key);
    }
    assert.equal(web.snapshot(),world.snapshot(), id+" diverged after "+lines.join(" "));
    if (id==="night-ferryman" && key===".") {
      // Compare the same logical half-second beat rendered once vs three
      // times. A view call must never consume pending orders or move a dock.
      const frame = world.view();
      for (let draw=0;draw<3;draw++) assert.equal(web.view(),frame);
      assert.equal(web.snapshot(),world.snapshot());
    }
    if (lines.length % 5 === 1) {
      web.restore(world.snapshot());
      assert.equal(web.view(),world.view());
    }
  }
  const result = web.records();
  assert.equal(result.app_result.outcome,expected,id+" "+web.recordsRaw());
  for (const [k,v] of Object.entries(fields)) assert.equal(result[k],v,id+" "+k);
  assert.deepEqual(world.records(),result);
  world.restore(web.snapshot());
  assert.equal(world.view(),web.view());
  const cli = spawnSync(fileURLToPath(path("stdio/"+id+"-stdio")), [], {
    input: [...lines,"records",""].join("\n"), encoding:"utf8", timeout:10000,
  });
  assert.equal(cli.status,0,cli.stderr);
  assert.ok(cli.stdout.includes(web.recordsRaw()), id+" line host differs: "+cli.stdout.slice(-500));
  web.update(1,"reset");
  assert.equal(web.snapshot(),initial);

  if (id === "tide-lines" || id === "glass-orchard") {
    web.update(3,"p");
    web.update(8,"p");
    web.update(8,"x");
    assert.equal(web.records().plays,0);
    web.update(3,"x");
    web.update(13,"reset");
    assert.equal(web.records().plays,1);
    web.reset();
  }
  if (id==="delta-works") {
    // Measure only the 15 advancing actions, excluding cursor and view.
    const advances = [];
    for (let pass=0;pass<20;pass++) {
      web.reset();
      for (const event of tape) {
        const start = performance.now();
        web.update(1,event);
        const cost = performance.now()-start;
        if (pass>=4 && (event==="x" || event==="z")) advances.push(cost);
      }
      assert.deepEqual(web.records(),result);
    }
    advances.sort((a,b)=>a-b);
    console.log("Delta Works 117 tiles",process.version,process.platform,process.arch,
      "linear memory",web.ex.memory.buffer.byteLength,"bytes",advances.length,
      "advances, median / p95 ms",advances[120].toFixed(4),advances[228].toFixed(4));
  }
  // Generate mixed inputs on a different seed. The other host restores
  // snapshots from the live run, so pending inputs must survive too.
  let rng = 8128;
  web.reset(37n);
  const keys = ["a","w","d","s","x","z","i","l","b","f","?","tick","tick","tick"];
  const samples = [];
  let maxSave = 0;
  for (let i=0;i<256;i++) {
    rng = (Math.imul(1664525,rng)+1013904223) >>> 0;
    const start = performance.now();
    web.update(1,i%47===46 ? "reset" : keys[rng%keys.length]);
    const frame = web.view();
    samples.push(performance.now()-start);
    const save = web.snapshot();
    maxSave = Math.max(maxSave,Buffer.byteLength(save));
    if (i % 7 === 0) {
      world.restore(save);
      assert.equal(world.snapshot(),save,id+" input "+i);
      assert.equal(world.view(),frame,id+" frame "+i);
      assert.equal(world.recordsRaw(),web.recordsRaw());
    }
  }
  assert.ok(maxSave < 2048);
  samples.sort((a,b)=>a-b);
  console.log(id, expected, "web/plaza/stdio OK", wasm.length, "bytes, max sampled save", maxSave,
    "bytes, update + view p95", samples[Math.floor(.95*samples.length)].toFixed(3), "ms");
}

assert.deepEqual(routes.map(([id])=>id).sort(),[...midway.keys()].sort());
for (const route of routes) {
  try { await verify(route); }
  catch (error) { console.error(route[0],error); process.exitCode=1; }
}
