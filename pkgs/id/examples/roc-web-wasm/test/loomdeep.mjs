// Usage: node loomdeep.mjs after the three Loomdeep host builds.
// Oracles: hand-calculated openings, invariant checks, a single-step
// reference for batching, and equality across independent Roc hosts.
// ABI parity contracts: ../ABI.md (web_* ABI v1 via WebWasmApp.instantiate),
// ../../roc-world/ABI.md (plaza_* ABI v1 aliased to web_*), and
// ../../roc-stdio/platform.roc (native x64musl stdio build).
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {spawnSync} from "node:child_process";
import {fileURLToPath} from "node:url";
import {WebWasmApp,parseTickIntervals} from "../web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument "+process.argv[2]);
const path = file=>new URL("../../../apps/loomdeep/"+file,import.meta.url);
const bytes = await readFile(path("web/loomdeep-web.wasm"));
const web = await WebWasmApp.instantiate(bytes);
const {instance} = await WebAssembly.instantiate(await readFile(path("program/loomdeep.wasm")),{});
const ex = Object.fromEntries(Object.entries(instance.exports)
  .map(([name,value])=>[name.replace(/^plaza_/,"web_"),value]));
const world = new WebWasmApp(ex,ex.web_init(0n));
const reset = seed=>{ web.reset(BigInt(seed)); world.reset(BigInt(seed)); };
let maximum = 0;
const times = [];
function same() {
  const snap = web.snapshot();
  maximum = Math.max(maximum,snap.length);
  assert.ok(snap.length <= 256);
  assert.equal(world.snapshot(),snap);
  assert.equal(world.view(),web.view());
  assert.deepEqual(world.records(),web.records());
  return snap;
}
function both(p,key) {
  const start = performance.now();
  web.update(p,key);
  web.view();
  times.push(performance.now()-start);
  world.update(p,key);
  return same();
}
reset(0);
const pristine = same();
const tape = ["x","d","a","z","f","z","b","z"];
for (const key of tape) both(1,key);
const cli = spawnSync(fileURLToPath(path("stdio/loomdeep-stdio")),[],{
  input:[...tape,"records",""].join("\n"),encoding:"utf8",timeout:10000,
});
assert.equal(cli.status,0,cli.stderr);
assert.ok(cli.stdout.includes(web.recordsRaw()),cli.stdout.slice(-800));

// Sequence with two distinct IDs, a blocked observer, a pending commit
// restored by the other host and a shorter counter-order.
reset(0);
both(13,"p"); both(82,"p");
both(13,"SNNNNNFNNNNN");
both(82,"MNNNNNFNNNNN");
const ready = both(13,"z");
assert.equal(both(13,"h"),ready);
assert.equal(both(99,"x"),ready);
assert.equal(both(99,"reset"),ready);
world.restore(ready);
both(82,"x");
const first = web.records();
assert.equal(first.day,1);
assert.equal(first.iris.ram,"MN.NNNFNNNNN");
assert.equal(first.iris.hp,15);
assert.equal(first.iris.ore,7);
assert.equal(first.moss.food,21);
const saved = same();
for (const bad of ["",ready+"|",saved.replace("SNNNNN","<NNNNN"),"L1|"+"x".repeat(260)]) {
  web.restore(bad);
  assert.equal(web.snapshot(),pristine);
}

// A year of identical colonies ties the arena. With the same programs
// in Expedition, time continues across 20 winters without replay growth.
reset(1);
both(1,"t");
for (let i=0;i<4;i++) both(1,"z");
assert.equal(web.records().app_result.outcome,"draw");
assert.equal(web.records().day,48);
const terminal = same();
assert.equal(both(1,"z"),terminal);
reset(1);
for (let i=0;i<80;i++) {
  const before = web.snapshot();
  web.update(1,"z");
  for (let j=0;j<12;j++) world.update(1,"x");
  assert.equal(web.records().day,(i+1)*12, before);
  assert.equal(web.records().app_result.outcome,"in_progress");
  const checkpoint = same();
  world.restore(checkpoint);
  same();
}
assert.equal(web.records().year,21);
assert.ok(web.records().moss.depth >= 3);
console.log("After 20 years",web.recordsRaw());
reset(1);
both(1,"r");
assert.deepEqual(parseTickIntervals(web.wants()),[1000]);
for (let i=0;i<48;i++) {
  web.sendHostEvent({cap:"time.tick",interval:1000,now:i*1000});
  world.update(0,"tick");
  same();
}
assert.equal(web.records().day,48);
assert.deepEqual(parseTickIntervals(web.wants()),[]);

// Property oracle over varied programs, seeds, editor choices and
// commands. Repeated restores must preserve every future transition.
let rng = 7447;
const random = n=>{rng=(Math.imul(rng,1664525)+1013904223)>>>0; return (rng>>>8)%n;};
const alphabet = "FMBGSPCJH?NOVD";
for (let sample=0;sample<48;sample++) {
  reset(random(64));
  const program = Array.from({length:12},()=>alphabet[random(alphabet.length)]).join("");
  both(1,program);
  for (let j=0;j<20;j++) {
    const key = "adwsxzxxz"[random(9)];
    const snap = both(1,key);
    const {moss,iris} = web.records();
    for (const hall of [moss,iris]) {
      assert.match(hall.ram,/^[FMBGSPCJH?NOVD.]{12}$/);
      assert.ok([hall.a,hall.b,hall.c].every(p=>p>=0 && p<24));
      assert.ok(hall.hp<=20 && hall.food<=48 && hall.ore<=48);
    }
    if (j%3===0) { world.restore(snap); same(); }
  }
}
times.sort((a,b)=>a-b);
console.log("Loomdeep web/world/stdio parity OK", bytes.length,"Wasm bytes", maximum,
  "max sampled save bytes, web update+view p95", times[Math.floor(times.length*.95)].toFixed(3),"ms");
