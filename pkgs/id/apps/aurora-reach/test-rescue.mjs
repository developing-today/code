// Run on Fleet after the web build: node apps/aurora-reach/test-rescue.mjs
// The pilot reads no guest state to plan a trip. A separate signed grid
// model predicts each turn, including the dangers shown before moving.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length!==2) throw new Error("Unexpected argument");
const bytes=await readFile(new URL("./web/aurora-reach-web.wasm",import.meta.url));
const live=await WebWasmApp.instantiate(bytes);
const resumed=await WebWasmApp.instantiate(bytes,831n);
const boards=[
  {home:82,targets:[79,23,42],can:73,pearl:9,enemies:[39],
    rocks:[3,4,18,19,26,36,37,52,56,57,61,63,70,96,97]},
  {home:93,targets:[78,41,14],can:55,pearl:6,enemies:[38,63],
    rocks:[1,9,15,22,26,28,30,31,35,39,46,47,60,61,64,68,70,71,79,85,86]},
  {home:92,targets:[75,23,8],can:49,pearl:3,enemies:[40,57],
    rocks:[5,6,12,13,17,20,26,30,31,35,37,46,51,54,59,60,62,66,67,73,74,80,81,82,96]},
];
const x=n=>n%11, y=n=>Math.floor(n/11);
const distance=(a,b)=>Math.abs(x(a)-x(b))+Math.abs(y(a)-y(b));
const upgrades=["tank","armor","jets"];
const animals=["fox","rabbit","bear"];
const actions="wdsaWDSA.";
const absent=99;
function sector(seed,stage,prior={}) {
  const {tank=0,armor=0,jets=0,total=0,score=0}=prior;
  const map=boards[stage-1], permutation=["012","021","102","120","201","210"][seed];
  const flip=n=>seed%2 ? n+10-2*x(n) : n;
  const [fox,rabbit,bear]=[...permutation].map(i=>flip(map.targets[i]));
  return {seed,stage,status:"playing",home:flip(map.home),pos:flip(map.home),h:0,
    turn:0,fuel:22+stage+5*tank,hull:3+armor,jumps:2+2*jets,score,total,saved:0,
    fox,rabbit,bear,can:flip(map.can),pearl:flip(map.pearl),tank,armor,jets,
    rocks:map.rocks.map(flip),enemies:map.enemies.map(flip)};
}
function forecast(r) {
  return r.enemies.map((from,i)=>{
    if (i===0 ? r.turn%2===0 : r.stage<3 && r.turn%2===1) return from;
    const dx=x(r.pos)-x(from),dy=y(r.pos)-y(from);
    const moves=[Math.sign(dx),11*Math.sign(dy)];
    if (Math.abs(dy)>Math.abs(dx)) moves.reverse();
    for (const d of moves) {
      if (d && from+d!==r.home && !r.rocks.includes(from+d)) return from+d;
    }
    return from;
  });
}
function advance(r,cmd) {
  if (r.status==="upgrade" && upgrades.includes(cmd))
    return sector(r.seed,r.stage+1,{...r,[cmd]:r[cmd]+1});
  if (r.status!=="playing" || cmd.length!==1 || !actions.includes(cmd)) return r;
  const jump="WDSA".includes(cmd),wait=cmd===".";
  const h=wait?r.h:"wdsa".indexOf(cmd.toLowerCase());
  const pos=wait?r.pos:r.pos+[ -11,1,11,-1 ][h]*(jump?2:1);
  if (pos<0 || pos>=99 || (jump&&!r.jumps) || distance(pos,r.pos)>2 || r.rocks.includes(pos)) return r;
  const enemies=forecast(r);
  const hurt=!jump && pos!==r.home && enemies.some((to,i)=>
    to===pos || (r.enemies[i]===pos && to===r.pos));
  const t={...r,pos,h,enemies,turn:r.turn+1,
    hull:r.hull+(pos===r.bear?1:0)-Number(hurt),jumps:r.jumps+(pos===r.fox?2:0)-Number(jump),
    fuel:r.fuel-1+(pos===r.rabbit?4:0)+(pos===r.can?6:0)};
  for (const key of animals) if(pos===r[key]) {
    t[key]=absent;
    t.saved++; t.total++; t.score+=150;
  }
  if (pos===r.can) t.can=absent;
  if (pos===r.pearl) {t.pearl=absent;t.score+=300;}
  if (pos===t.home && t.saved>=2) {
    t.status=t.stage===3?"won":"upgrade";
    t.score+=500+10*t.fuel+(t.saved===3?200:0);
  } else if (!t.hull || !t.fuel) t.status="lost";
  return t;
}

// A bounded beam keeps several approaches to each island. Prefer a
// shorter way to the next goal, but retain escape and healing options.
function plan(start,perfect=false,quota=2) {
  let beam=[{r:start,route:""}];
  for(let depth=0;depth<start.fuel+10;depth++) {
    const children=new Map();
    for(const {r,route} of beam) for(const cmd of actions) {
      const t=advance(r,cmd);
      if (r===t || t.status==="lost") continue;
      const left=animals.map(k=>t[k]).filter(n=>n!==absent);
      const need=Math.max(0,(perfect?3:quota)-t.saved);
      const extras=perfect?[t.pearl,t.can].filter(n=>n!==absent):[];
      if(t.status!=="playing") {
        if(!need && !extras.length) return route+cmd;
        continue;
      }
      const targets=[...(need?left:[]),...extras];
      if(!targets.length) targets.push(t.home);
      const rank=100*(need+extras.length)+5*Math.min(...targets.map(n=>distance(t.pos,n)))
        -t.hull*2-t.jumps-t.fuel*0.2;
      const id=[t.pos,...t.enemies,t.jumps,t.fox,t.bear,t.rabbit,t.can,t.pearl].join("/");
      if(!children.has(id) || children.get(id).rank>rank)
        children.set(id,{r:t,rank,route:route+cmd});
    }
    beam=[...children.values()].sort((a,b)=>a.rank-b.rank).slice(0,128);
  }
  assert.fail("No route for seed "+start.seed+" stage "+start.stage);
}

let expected, moves=0, saves=0;
function check(context) {
  const r=live.records();
  assert.equal(r.mode,"rescue");
  const oracle={...expected,next:forecast(expected)};
  for(const [k,value] of Object.entries(oracle)) {
    if(k==="rocks") assert.deepEqual(new Set(r[k]),new Set(value),context+" islands");
    else assert.deepEqual(r[k],value,context+" field "+k+" at "+live.snapshot());
  }
}
function start(seed) {
  live.reset();
  live.update(1,"rescue "+seed);
  expected=sector(seed,1);
  check("launch");
}
function move(cmd) {
  const next=advance(expected,cmd);
  const before=live.snapshot();
  live.update(1,cmd);
  if(expected===next) assert.equal(live.snapshot(),before,"rejected input consumed a turn");
  expected=next;
  check(cmd);
  moves++;
}
function checkpoint() {
  const save=live.snapshot();
  assert.ok(save.startsWith("LR1 ") && save.length<=256);
  resumed.restore(save);
  assert.equal(resumed.snapshot(),save);
  // The note is transient feedback for a rejected command and is
  // not part of the LR1 log, so it alone may differ after a reload.
  const strip=r=>{const o=JSON.parse(r); delete o.note; return o;};
  assert.deepEqual(strip(resumed.recordsRaw()),strip(live.recordsRaw()));
  assert.ok(resumed.view().includes("Last Rescue"));
  saves++;
}

start(0);
for(const cmd of ["S","tank","bad input","a","w","W","D","S","D"]) move(cmd);
checkpoint();
start(0);
for(let n=0;n<23;n++) move(".");
assert.equal(expected.status,"lost");
assert.equal(expected.fuel,0);
move("d"); move("jets"); checkpoint();
start(0);
// Meet the hunter in clear water, then wait for it to close in.
for(const key of "wwwd") move(key);
for(let n=0;n<10 && expected.status==="playing";n++) move(".");
assert.equal(expected.status,"lost");
assert.equal(expected.hull,0);
assert.ok(expected.fuel>0);
checkpoint();

for(let seed=0;seed<6;seed++) {
  start(seed);
  const cmds=[];
  for(let stage=1;stage<=3;stage++) {
    const perfect=seed===0 && stage===1;
    const path=plan(expected,perfect);
    cmds.push(path);
    for(const [i,key] of [...path].entries()) {
      move(key);
      if(i===Math.floor(path.length/2)) checkpoint();
    }
    if(perfect) assert.deepEqual([expected.saved,expected.can,expected.pearl],[3,99,99]);
    assert.equal(expected.status,stage===3?"won":"upgrade");
    checkpoint();
    move("a");
    if(stage<3) {
      const perk=upgrades[(seed+(seed>=3?0:stage-1))%3];
      cmds.push(perk);
      move(perk);
      checkpoint();
    }
  }
  assert.ok(expected.total>=6);
  console.log("Rescue route "+JSON.stringify({seed,cmds,score:expected.score,total:expected.total}));
}
// Can a player actually save every animal? Require nine survivors on
// each chart, including each permutation of the perk locations.
for(let seed=0;seed<6;seed++) {
  start(seed);
  for(let stage=1;stage<=3;stage++) {
    for(const cmd of plan(expected,false,3)) move(cmd);
    assert.equal(expected.total,stage*3);
    if(stage<3) move("tank");
  }
  assert.equal(expected.status,"won");
  checkpoint();
  console.log("Rescue perfect",seed,expected.total,expected.score);
}
// Ace's nine-rescue route must leave room for a better score on every
// chart. Take an extra pearl and tank in the opening bay.
for(let seed=0;seed<6;seed++) {
  start(seed);
  for(let stage=1;stage<=3;stage++) {
    for(const cmd of plan(expected,stage===1,3)) move(cmd);
    if(stage<3) move("tank");
  }
  assert.equal(expected.status,"won");
  assert.equal(expected.total,9);
  assert.ok(expected.score>3760);
  console.log("Rescue beat Ace",seed,expected.score);
}
console.log("Rescue oracle verified",moves,"actions,",saves,"checkpoint replays, 54 sectors and both loss conditions");
