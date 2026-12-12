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
  ["orbit-sweep","aawddwddwaaw".repeat(2),"won",{p1:1132}],
  ["ice-crown","uuu"+"x".repeat(16),"p3",{p1:11,p2:9}],
  ["domino-docks","uuu"+"x".repeat(24),"p3",{p1:42,p2:28,p3:46,p4:33,turns:24}],
  ["ribbon-rush","d".repeat(8)+"s".repeat(6)+"a".repeat(8)+"wwwdddd","won",{p1:781}],
  ["tide-merge","aawwwaaxaw","won",{p1:771,slides:9}],
  ["rune-caverns","d".repeat(10)+"s".repeat(6)+"a".repeat(10)+"s".repeat(6),"won",{seat:1,p1:474}],
  ["burrow-bell","d".repeat(10)+"s".repeat(8)+"a".repeat(10)+"w".repeat(8),"won",{p1:441}],
  ["volt-vault","ddwdddddxdddwddddd"+"dddwddddxddwdddddd"+"dwddddddxdddwddddd","won",{p1:776}],
  ["comet-rally","awxdwxdwxawxawxdwx","won",{p1:730}],
  ["quarry-four","uuu"+"xdxddxdddx".repeat(3)+"x","p1",{p1:136,p2:3,p3:3,p4:3,turns:13}],
  ["citadel-race","uuu"+[1,0,0,0,0,0,2,0,0,0,2,0,2,3,0,0,0,0].map(k=>"d".repeat(k)+"x").join(""),"p1",{p1:59,p2:8,p3:0,p4:8,turns:18}],
  // The guest picks legal practice moves for humans, explicit c steps
  // for the three rivals. Check bounded termination on every host.
  ...["brass-darts","vault-dice","lantern-lanes","compass-flip","euchre-table","harbor-auction","coral-casino","summit-bluff"]
    .map(id=>[id,"?".repeat(640),null,{humans:1,difficulty:2}]),
  ["morris-mill","xsxwdxssdxwxsaaxwddxwx","A",{"turns":7,"a_stones":3,"b_stones":3}],
  ["pebble-sow","xaxdxdxaxxdx","A",{"turns":7,"a_score":9,"b_score":3}],
  ["lantern-boxes","xxxdxxxxxxxxx","B",{"turns":12,"a_score":0,"b_score":4}],
  ["crown-crossing","xwwdddxaaasxdddxwaaaf","A",{"turns":5,"a_pawns":4,"b_pawns":3}],
  ["orchard-eights","xxxxx","won",{"turn":5,"hand":0,"rival":1,"score":123}],
  ["pyramid-sun","xdxdxdxaaaaxaxazaxaxax","cleared",{"turn":6,"cleared":10,"score":130}],
  ["pairs-parlor","xdssxwwxsaxddwxssxwwdxsaxaxddsxwxdsx","rose",{"turn":6,"rose":6,"teal":0}],
  ["crest-tricks","xxxxxxxx","won",{"turn":8,"score":6,"rival":2}],
  ["shutter-nine","aaaxzaaxzdxdddxzdddxddxzddxzaxz","blocked",{"score":44,"turns":6,"remaining":1}],
  ["pig-picnic","xxxxzxxxzxzxxxx","p1",{"score":30,"p1":30,"p2":13,"rolls":12}],
  ["summit-dice","xdxddddaa","summited",{"score":33,"peaks":3,"pitches":9,"steps":12}],
  ["fleet-five","dxzbdxdxzzddxdxzdxz","delivered",{"score":15,"voyages":3,"ships":3}],
  ["velvet-twenty-one","xxzxzxzxzxz","draw",{"chips":10,"rounds":5}],
  ["moon-wheel","dxxxaxxax","won",{"chips":22,"rounds":6,"pocket":1}],
  ["twin-banco","dxaxdxaxdxax","won",{"chips":12,"rounds":6}],
  ["gilded-draw","xdzaazxxxxxxxxzdzdzx","won",{"chips":7,"rounds":5}],
  ["honey-run","w.d.d.w.w.a.a.w.w....","harvested",{"honey":10,"ticks":12,"score":136}],
  ["pinwheel-pier","s......x................x.","jackpot",{"rounds":3,"ticks":23,"score":16}],
  ["rain-diver","s.s.s.x.s.s.s.x.s.s.x.s.s.s.","landed",{"depth":30,"gusts":1,"ticks":14,"score":415}],
  ["paper-comet","dddddwddddwddsdddwddddwddddwddsdwddd","won",{"passes":3,"folds":0,"stars":3,"perches":4}],
  ["crank-castle","a.x.dl.m.m.dl.x.aj.x.dl.dl.m.d.x.aj.j.m.dl.m.aj.j.x.","won",{"floors":5,"hooks":10,"beats":22}],
  ["glimmer-otter","dddsddwddwwaawwxaadssdddwwdddd","won",{"pearls":3,"air":7,"steps":29}],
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
  assert.equal(web.records().app_result.outcome,"in_progress",id+" starts active");
  assert.ok(web.view().trim());
  assert.equal(web.records().app_result.app_id,id);
  assert.equal(web.view(),world.view());
  const lines = [];
  // Ice Crown skips trapped players. Attribute each newly missing ice
  // tile to the player who actually moved, then add the survivor bonus.
  const distances=[0,0,0,0];
  let slides=0;
  for (let key of tape) {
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
      web.sendHostEvent({cap:"time.tick",interval,now:lines.length*interval});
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
  if (expected===null) {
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
  } else assert.equal(result.app_result.outcome,expected,id+" "+web.recordsRaw());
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
