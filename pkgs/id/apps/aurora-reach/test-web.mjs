// Usage: node apps/aurora-reach/test-web.mjs after building its web target.
// The oracle uses signed Cartesian coordinates and an independent route
// planner. Full paths and player identities stay outside the Roc snapshot.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/aurora-reach-web.wasm",import.meta.url));
const live = await WebWasmApp.instantiate(bytes);
const other = await WebWasmApp.instantiate(bytes,333n);
const initial = live.snapshot();
const delta = (to,from) => (to - from + 6144) % 4096 - 2048;
const move = key => live.update(1,key);
let longest = 0;
function roundTrip() {
  const save=live.snapshot();
  assert.ok(save.startsWith("AR1 ") && save.length<=128);
  longest=Math.max(longest,save.length);
  other.restore(save);
  assert.equal(other.snapshot(),save);
  assert.equal(other.recordsRaw(),live.recordsRaw());
  assert.equal(other.view(),live.view());
}
for (const x of [0,7,8,63,64,72,2049,4088,4095]) {
  for (const y of [0,8,55,56,63,64,2088,4088,4095]) {
    move("sail "+x+" "+y);
    const r=live.records();
    assert.deepEqual([r.x,r.y,r.z,r.bit,r.score,r.visits],
      [x,y,(y>>6)*64+(x>>6), (x&15)===8 && (y&15)===8 ? ((y>>4)&3)*4+((x>>4)&3) : 16,0,0]);
    assert.ok(r.distance>=4);
    roundTrip();
    move("a"); move("s");
    assert.equal(live.records().x,(x+4095)%4096);
    assert.equal(live.records().y,(y+1)%4096);
  }
}
move("reset");
assert.equal(live.snapshot(),initial);
let score=0, streak=0, moves=0;
for(let i=1;i<=256;i++) {
  const {x,y,tx,ty,par}=live.records();
  const dx=delta(tx,x), dy=delta(ty,y);
  assert.equal(par,Math.abs(dx)+Math.abs(dy));
  assert.equal(tx%16,8);
  assert.equal(ty%16,8);
  // An occasional excursion of two steps should break a perfect chain.
  const detour=i%13===0;
  if(detour) { move("w"); move("s"); moves+=2; }
  for(const key of (dx<0?"a":"d").repeat(Math.abs(dx))+(dy<0?"w":"s").repeat(Math.abs(dy))) {
    move(key);
    if(++moves%31===0) roundTrip();
  }
  const r=live.records();
  streak=detour?0:Math.min(streak+1,4);
  score+=100+25*streak+(i%8===0?100:0);
  assert.deepEqual([r.x,r.y,r.visits,r.score,r.streak,r.steps],[tx,ty,i,score,streak,0]);
  roundTrip();
}
move("sail 72 72");
assert.equal(live.records().score,score);
assert.equal(live.records().streak,0);
const before=live.snapshot();
for(const cmd of ["sail -1 -1","sail 1 4096","sail 1 2 3","sail 1\nreset","sail 1 1.0","S!","x".repeat(1000)]) {
  move(cmd);
  assert.equal(live.records().ok,false,cmd);
  assert.equal(live.snapshot(),before);
}
for(const bad of ["","AR1 ",before+" 0",before.replace(/^AR1 [0-9]+/,"AR1 4096"),"AR1 "+"1 ".repeat(120)]) {
  live.restore(bad);
  assert.equal(live.snapshot(),initial);
}
// Legacy AR1 without the aid field loads; go aid is capped at four
// steps per leg, forfeits the chain bonus, and a spent aid errors
// without changing the save.
live.restore(initial.replace(/ 0$/,""));
assert.equal(live.snapshot(),initial);
for(let i=0;i<4;i++) move("go");
assert.deepEqual([live.records().visits,live.records().score,live.records().streak,live.records().aids],[1,100,0,0]);
for(let i=0;i<4;i++) move("go");
assert.equal(live.records().aids,4);
const aided=live.snapshot();
move("go");
assert.equal(live.records().ok,false);
assert.equal(live.snapshot(),aided);
live.restore("AR1 4 8 1 8 8 18446744073709551615 0 0 4 0 0 0 0 0");
assert.equal(live.snapshot(),initial);
console.log("Aurora Reach verified 81 launch sites, 256 deliveries,",moves,"steps, max sampled save",longest,"bytes");
