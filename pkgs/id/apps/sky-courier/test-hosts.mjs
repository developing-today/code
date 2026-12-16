// Usage: node test-hosts.mjs, after building web, program and stdio.
// Oracles: worked route, independent trade model, solvency invariant,
// identical views and records after changing host and resuming a checkpoint.
import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {readFile} from "node:fs/promises";
import {fileURLToPath} from "node:url";
import {WebWasmApp} from "../../examples/roc-web-wasm/web/runtime.mjs";
if (process.argv.length !== 2) throw new Error("usage: node test-hosts.mjs");
const file = name=>new URL(name,import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file("web/sky-courier-web.wasm")));
const {instance} = await WebAssembly.instantiate(await readFile(file("program/sky-courier.wasm")), {});
const ex = Object.fromEntries(Object.entries(instance.exports).map(([k,v])=>[k.replace(/^plaza_/,"web_"),v]));
const plaza = new WebWasmApp(ex,ex.web_init(19n));
const initial = app.snapshot();
const board = ()=>app.records();
const sum = xs=>xs.reduce((a,b)=>a+b,0);
let checks = 0;

function resume() {
  const point = app.snapshot();
  plaza.restore(point);
  assert.equal(plaza.snapshot(),point);
  assert.deepEqual(plaza.records(),board());
  assert.equal(plaza.view(),app.view());
  app.restore(plaza.snapshot());
  assert.equal(app.snapshot(),point);
}

function send(cmd, expectOk=true) {
  app.update(1,cmd);
  const r = board();
  assert.equal(r.ok,expectOk,cmd+" "+r.message);
  assert.ok(r.credits>=3 || sum(r.cargo)>0);
  assert.ok(sum(r.cargo)<=r.capacity);
  assert.deepEqual(r.prices,r.market[r.port]);
  assert.equal(r.tier,Math.min(3,Math.floor(r.flights/2)));
  assert.equal(r.capacity,4+r.tier);
  assert.equal(r.won,r.delivered.every((n,i)=>n===r.required[i]) && r.credits>=r.goal);
  assert.ok(r.imported.every((x,i)=>x>=0 && x<=r.cargo[i]));
  if (++checks % 23===0) resume();
  return r;
}

assert.deepEqual(board().market,[[3,8,12],[9,4,10],[6,11,5]]);
assert.deepEqual(board().destinations,[1,2,0]);
send("sell 1",false);
send("next",false);
send("fly 0",false);
send("buy 0 junk",false);
send("fly 99",false);
send("buy 2");
send("sell 2");
assert.deepEqual(board().delivered,[0,0,0]);
send("reset");
assert.equal(app.snapshot(),initial);
const leg=(i,d,n)=>[...Array(n).fill("buy "+i),"fly "+d,...Array(n).fill("sell "+i)];
const trip=["pet 2", ...leg(0,1,4),...leg(1,2,4),...leg(2,0,3)];
for (const cmd of trip) send(cmd);
assert.ok(board().won);
assert.equal(board().credits,97);
assert.equal(board().app_result.score,3500);
resume();
send("buy 1",false);
const terminal=execFileSync(fileURLToPath(file("stdio/sky-courier-stdio")),[],{
  input:trip.join("\n")+"\n",encoding:"utf8",timeout:20000,
});
assert.match(terminal,/Voyage complete!/);
assert.match(terminal,/credits 97\/90/);
for(let voyage=2;voyage<=24;voyage++){
  const start=send("next");
  assert.equal(start.pet,2);
  assert.equal(start.voyage,voyage);
  assert.equal(start.flights,0);
  // All three exports are profitable. Sweep the optimal direction,
  // buying as many as fit, and prove that every voyage terminates.
  while(!board().won && board().flights<45) {
    const r=board();
    const i=r.port;
    const dest=r.destinations[i];
    assert.ok(r.market[dest][i]>r.prices[i]);
    const n=Math.min(Math.floor(r.credits/r.prices[i]),r.capacity);
    assert.ok(n>0);
    for (const cmd of leg(i,dest,n)) {
      send(cmd);
      if(board().won) break;
    }
  }
  assert.ok(board().won,"unsolved voyage "+voyage);
  resume();
}

let seed=1729;
const random = n=> (seed = (Math.imul(1664525,seed)+1013904223)>>>0) % n;
app.restore(initial);
for(let t=0;t<2400;t++){
  if(t%80===0 || board().won) app.restore(initial);
  const r=board();
  const verb=["buy","sell","fly","buy","sell","pet","invalid"][random(7)];
  const i=random(3);
  const model=structuredClone(r);
  let ok=true;
  if(verb==="pet") model.pet=i;
  else if(verb==="fly" && i!==r.port){
    model.port=i;
    model.imported=r.cargo;
    model.flights++;
  } else if(verb==="buy" && sum(r.cargo)<r.capacity && r.credits>=r.prices[i]){
    model.credits-=r.prices[i];
    model.cargo[i]++;
  } else if(verb==="sell" && r.cargo[i]>0){
    model.credits+=r.prices[i];
    model.cargo[i]--;
    if(model.imported[i]>0){
      model.imported[i]--;
      if(i===(r.port+2)%3) model.delivered[i]=1;
    }
  } else ok=false;
  const result=send(verb+" "+i,ok);
  for(const k of ["credits","cargo","port","pet","flights","imported","delivered"]) assert.deepEqual(result[k],model[k],k);
}
for(const bad of [initial+" 1",initial.replace("SC1","SC2"),initial.replace("24","-5"),"0".repeat(97),"SC1 0 0 0 0 24"]){
  app.update(1,"pet 2");
  app.restore(bad);
  assert.equal(app.snapshot(),initial);
}
console.log("Verified",checks,"actions, 24 voyages, native trade route and cross-host checkpoint restores");
