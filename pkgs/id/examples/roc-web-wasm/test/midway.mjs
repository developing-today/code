// Usage: node midway.mjs (after building all three Midway targets).
// Oracles: complete, hand-authored games, cross-host state equality and
// snapshot idempotence over a repeatable input stream. '.' advances time.
// ABI contract (`../ABI.md`, `web_*` ABI v1; `../../roc-world/ABI.md`,
// `plaza_*` ABI v1): compares `web/*-web.wasm` and `program/*.wasm`
// side-by-side via `plaza_* -> web_*` export remapping over `WebWasmApp`.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { WebWasmApp, parseTickIntervals } from "../web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument " + process.argv[2]);

import { midway } from "../web/midway.mjs";
import { routes } from "./playthroughs.mjs";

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
  assert.equal(web.records().app_result.outcome,"in_progress",id+" starts active");
  assert.ok(web.view().trim());
  assert.equal(web.records().app_result.app_id,id);
  assert.equal(web.view(),world.view());
  const lines = [];
  // Ice Crown skips trapped players. Attribute each newly missing ice
  // tile to the player who actually moved, then add the survivor bonus.
  const distances=[0,0,0,0];
  let slides=0, now=0;
  for (let key of tape) {
    if (key === "~") key = "tick";
    const ice=id==="ice-crown" && key==="x" && web.records().app_result.outcome==="in_progress";
    const skater=ice ? web.records().seat : 0;
    const holes=ice ? web.view().split("#").length-1 : 0;
    if (key==="?") {
      const r=web.records();
      if (r.app_result.outcome!=="in_progress") break;
      key=r.cpu?"c":"b";
    }
    if (key === ".") {
      const [interval] = parseTickIntervals(web.wants());
      assert.ok(interval, id+" must have an active clock");
      now += interval;
      web.sendHostEvent({cap:"time.tick",interval,now});
      world.update(1,"tick");
      lines.push("tick");
    } else {
      web.update(1,key);
      world.update(1,key);
      lines.push(key);
    }
    if (ice) {
      const crossed=web.view().split("#").length-1-holes;
      assert.ok(crossed>=1 && crossed<=6,"Each slide crosses one to six tiles");
      distances[skater-1]+=crossed;
      const r=web.records();
      assert.equal(r.turns,++slides);
      for (const [index,distance] of distances.entries()) {
        const player="p"+(index+1);
        const bonus=r.app_result.outcome===player ? 50 : 0;
        assert.equal(r[player],distance+bonus,player+" score after slide "+slides);
      }
    }
    assert.equal(web.snapshot(),world.snapshot(), id+" diverged after "+lines.join(" "));
    if ((id==="night-ferryman" || midway.get(id).family==="arcade" || id==="crank-castle") && key===".") {
      // Compare the same logical beat rendered once vs three
      // times. A view call must never consume pending orders or advance the game.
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
  if (expected===null || fields.cpu===false) {
    assert.match(result.app_result.outcome,/^(p[1-4]|draw)$/,id+" "+web.recordsRaw());
    assert.equal(result.cpu,false);
    const points=[result.p1,result.p2,result.p3,result.p4];
    assert.ok(points.every(n=>Number.isSafeInteger(n) && n>=0));
    if (id==="compass-flip") assert.equal(points.reduce((a,b)=>a+b),16+result.turns);
    if (id==="euchre-table") {
      assert.equal(points[0],points[2]);
      assert.equal(points[1],points[3]);
      assert.ok(Math.max(...points)>=10);
    }
    if (result.app_result.outcome!=="draw") assert.equal(result[result.app_result.outcome],Math.max(...points),id);
  }
  if (expected!==null) assert.equal(result.app_result.outcome,expected,id+" "+web.recordsRaw());
  if (midway.get(id).playhouse) {
    assert.equal(web.layout(360,820),web.view());
    assert.deepEqual(web.wants().subscribe,[]);
    const final=web.snapshot();
    web.update(1,"x");
    assert.equal(web.snapshot(),final);
  }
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
  if (midway.get(id).family) keys.push(...midway.get(id).keys.map(([key])=>key));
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
  if (midway.get(id).playhouse) {
    // Generate every supported human count and difficulty. Check that
    // every reported computer turn advances and saves replay on a separate host.
    const solo=midway.get(id).mode==="Solo";
    for (const humans of solo?[1]:[1,2,3,4]) for (const level of [2,3,1]) {
      web.reset(BigInt(101*humans+level));
      for (const key of "u".repeat(humans-1)+"v".repeat((level+1)%3)) web.update(1,key);
      const label=id+" humans "+humans+" level "+level;
      assert.equal(web.records().humans,humans,label);
      assert.equal(web.records().difficulty,level,label);
      if (solo) {
        for (const k of tape) web.update(1,k);
      } else {
        for (let t=0;t<660;t++) {
          const r=web.records();
          if (r.app_result.outcome!=="in_progress") break;
          assert.equal(r.cpu,r.seat>humans,label);
          const before=web.snapshot();
          web.update(1,r.cpu?"c":"b");
          assert.notEqual(web.snapshot(),before,label+" stalled at "+t);
        }
        assert.notEqual(web.records().app_result.outcome,"in_progress",label);
      }
      const save=web.snapshot();
      assert.ok(save.length<=2048,label);
      world.restore(save);
      assert.equal(world.snapshot(),save,label);
      assert.equal(world.view(),web.view(),label);
      assert.deepEqual(world.records(),web.records(),label);
    }
  }
  samples.sort((a,b)=>a-b);
  console.log(id, expected, "web/plaza/stdio OK", wasm.length, "bytes, max sampled save", maxSave,
    "bytes, update + view p95", samples[Math.floor(.95*samples.length)].toFixed(3), "ms");
}

assert.deepEqual(routes.map(([id])=>id).sort(),[...midway.keys()].sort());
for (const route of routes) {
  try { await verify(route); }
  catch (error) { console.error(route[0],error); process.exitCode=1; }
}
