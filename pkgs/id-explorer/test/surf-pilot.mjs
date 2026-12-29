// Fleet, from pkgs/id-explorer after staging the guest: node test/surf-pilot.mjs
// Use only ordinary steering. Never teleport the boat or edit a game save.
import assert from "node:assert/strict";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { captureReplay, continueReplay, verifyReplay, replayCursor } from "../reach/surf-replay.mjs";
import { createSurf, stepSurf, upgradeSurf, storeSurf, restoreSurf } from "../reach/surf-world.mjs";

if(process.argv.length!==2) throw new Error("Usage: node test/surf-pilot.mjs");
const bytes=await readFile(new URL("../built/try/player/apps/aurora-reach-web.wasm",import.meta.url));
const guest=await WebWasmApp.instantiate(bytes);
const still={x:0,y:0,dash:false},left={x:-1,y:0,dash:false};
const distance=(a,b)=>Math.hypot(a.x-b.x,a.y-b.y);
const pages=()=>guest.ex.memory.buffer.byteLength/65536;
const startPages=pages(),start=performance.now();
let frames=0;
function tick(s,control) {
  stepSurf(s,control);
  frames++;
  assert.ok(Number.isFinite(s.boat.vx+s.boat.vy+s.score+s.remaining));
  assert.ok(s.boat.x>=30 && s.boat.x<=1070 && s.boat.y>=30 && s.boat.y<=870);
}

// A motionless player still faces the clock and pursuing krakens.
for(const [level,time,hull] of [[0,48,5],[1,35,3],[2,25,2]]) {
  const s=createSurf(guest,{seed:0,level});
  assert.deepEqual([s.remaining,s.hull,s.score],[time,hull,0]);
  const closest=()=>Math.min(...s.enemies.map(e=>distance(e,s.boat)));
  const before=closest();
  for(let i=0;i<120;i++) tick(s,still);
  assert.ok(Math.abs(s.remaining-(time-2))<0.11,"idle clock must advance at 60 Hz");
  assert.ok(closest()<before,"enemies must close on an idle boat");
  for(let i=0;i<=time*60 && s.status==="playing";i++) tick(s,still);
  assert.equal(s.status,"lost");
  assert.ok(s.remaining<=0 || s.hull===0);
  assert.equal(s.total,0);
}

// Drive into the first rescue and wait away from port. The hunter must
// inflict real damage, and the shield must prevent a second immediate hit.
{
  const s=createSurf(guest,{level:1,seed:0});
  for(let i=0;i<65;i++)tick(s,left);
  assert.equal(s.tow,1);
  for(let i=0;i<450 && s.hull===3;i++)tick(s,still);
  assert.equal(s.hull,2);
  assert.ok(s.boat.shield>0);
  for(let i=0;i<45;i++)tick(s,still);
  assert.equal(s.hull,2);
  while(s.status==="playing" && s.frame<1600)tick(s,still);
  assert.equal(s.hull,0);
  assert.ok(s.remaining>0);
}
// A player in the harbor can intercept the first charge with a dash.
// The contact must grant a stun and leave the hull intact.
{
  const s=createSurf(guest,{level:0,seed:0});
  const e=s.enemies[0];
  for(let i=0;i<320 && distance(e,s.boat)>55;i++)tick(s,still);
  assert.ok(distance(e,s.boat)<=55);
  tick(s,{x:e.x-s.boat.x,y:e.y-s.boat.y,dash:true});
  assert.deepEqual([e.mode,s.score,s.hull],["stunned",40,5]);
  for(let i=0;i<25;i++)tick(s,still);
  // This dash carries the boat through the nearby pearl. Verify that
  // only the pearl pays out while the same stunned hunter overlaps us.
  assert.deepEqual([s.rules.stuns,s.rules.pearls,s.score],[1,1,120]);
  assert.equal(s.rules.cooldown,0);
  assert.equal(e.mode,"stunned");
}
console.log("Surf hazard checks passed, including autonomous damage, hull loss and a dash counter");

function launch(dash) {
  const s=createSurf(guest,{level:0,seed:0});
  const x=s.boat.x;
  tick(s,{...left,dash});
  for(let i=0;i<5;i++) tick(s,left);
  const travelled=x-s.boat.x;
  assert.ok(s.boat.x<x);
  if(dash) {
    const cooldown=s.cooldown;
    assert.ok(cooldown>0);
    tick(s,{...left,dash});
    assert.ok(s.cooldown<cooldown,"a second dash must not reset cooldown");
  }
  return travelled;
}
assert.ok(launch(true)>launch(false)*1.5);

// Find a route through the centers of open channels. No game pathfinder,
// pre-recorded positions or access to the simulation's collision routines.
const cell=p=>Math.floor(p.y/100)*11+Math.floor(p.x/100);
const center=i=>({x:i%11*100+50,y:Math.floor(i/11)*100+50});
function course(from,to,rocks) {
  const src=cell(from),dst=cell(to);
  const queue=[src],prev=new Map([[src,null]]);
  for(const i of queue) {
    if(i===dst) break;
    for(const j of [i-1,i+1,i-11,i+11]) {
      if(j<0 || j>=99 || Math.abs(i%11-j%11)>1 || prev.has(j) || rocks.includes(j)) continue;
      queue.push(j);prev.set(j,i);
    }
  }
  assert.ok(prev.has(dst),"unreachable target "+dst+" from "+src);
  const path=[];
  for(let p=dst;p!==src;p=prev.get(p)) path.push(center(p));
  return path.reverse();
}
function drive(s,order) {
  const waypoints=[...order.map(i=>s.friends[i]),s.home];
  const path=waypoints.flatMap((to,i)=>course(i?waypoints[i-1]:s.boat,to,s.rocks));
  const initialHull=s.hull,commands=[];
  let point=0;
  for(let frame=0;frame<3600 && s.status==="playing";frame++) {
    // Anticipate drift at a bend. Use a cardinal key even on the corners
    // so the trace can be played through an ordinary browser keyboard.
    const {x,y,vx,vy}=s.boat;
    const coast={x:x+0.08*vx,y:y+0.08*vy};
    while(point+1<path.length && distance(path[point],coast)<13) point++;
    const dx=path[point].x-coast.x,dy=path[point].y-coast.y;
    const a=Math.abs(dx)>Math.abs(dy)?Math.sign(dx):0,b=a?0:Math.sign(dy);
    const last=commands.at(-1);
    if(last && last[0]===a && last[1]===b) last[3]++;
    else commands.push([a,b,false,1]);
    const {score,safe}=s,pearls=s.pearls.length;
    tick(s,{x:a,y:b,dash:false});
    const banked=s.safe-safe;
    const pickups=pearls-s.pearls.length;
    let gain=80*pickups+100*banked+[0,0,100,300][banked];
    if(s.status==="won" || s.status==="upgrade") {
      gain+=10*Math.floor(s.remaining)+(initialHull===s.hull?150:0);
    }
    assert.equal(s.score,score+gain,JSON.stringify({stage:s.stage,frame,score,banked,pickups,
      gain,hull:s.hull,initialHull,remaining:s.remaining,status:s.status}));
  }
  return commands;
}

const orders=[[0,1,2],[0,2,1],[1,0,2],[1,2,0],[2,0,1],[2,1,0]];
const perks=["turbo","armor","magnet"];
function voyage(seed,level) {
  const attempts=[];
  for(const order of orders) {
    const run={seed,level,stages:[],upgrades:[]};
    const s=createSurf(guest,{seed,level});
    for(let stage=1;stage<=3;stage++) {
      assert.deepEqual([s.stage,s.status,s.safe],[stage,"playing",0]);
      run.stages.push(drive(s,order));
      if(s.status==="lost") break;
      assert.deepEqual([s.safe,s.total,s.status],[3,3*stage,stage===3?"won":"upgrade"]);
      if(stage===3) break;
      const choice=perks[(seed+stage-1)%3];
      const earned=s.score;
      run.upgrades.push(choice);
      upgradeSurf(s,choice);
      assert.equal(s.score,earned);
    }
    if(s.status!=="won") {
      attempts.push([order.join(""),s.stage,s.safe,s.hull,s.remaining]);
      continue;
    }
    run.score=s.score;
    upgradeSurf(s,"again");
    assert.deepEqual([s.stage,s.status,s.score,s.lap],[1,"playing",run.score,1]);
    console.log("Surf win",seed,level,run.score,run.stages.map(a=>a.length),"groups");
    return run;
  }
  assert.fail("No win on "+seed+"/"+level+" "+JSON.stringify(attempts));
}
// An interrupted voyage must resolve to the same physical scene, cooldown
// and rules, even while coasting, with no serialized positions.
{
  const s=createSurf(guest,{level:1,seed:2});
  for(let i=0;i<137;i++) tick(s,{x:Math.sin(i/50),y:-.45,dash:i===27});
  const file=JSON.parse(JSON.stringify(storeSurf(s)));
  const other=await WebWasmApp.instantiate(bytes);
  const copy=restoreSurf(other,file);
  for(const field of ["boat","enemies","trail","friends","remaining","score","cooldown"]) {
    assert.deepEqual(copy[field],s[field],field+" changed after reload");
  }
  assert.equal(restoreSurf(other,{...file,input:file.input+"?"}),null);
  assert.equal(restoreSurf(other,{...file,end:file.end+"!"}),null);
}
const first=voyage(0,0);
for(let seed=1;seed<6;seed++) voyage(seed,0);

// Replay the exact same grouped controls against a new WebAssembly instance.
const fresh=await WebWasmApp.instantiate(bytes);
const replica=createSurf(fresh,{seed:first.seed,level:first.level});
let prefix=[],file;
for(const [i,commands] of first.stages.entries()) {
  for(const [x,y,dash,n] of commands)
    for(let t=0;t<n;t++) tick(replica,{x,y,dash});
  file=JSON.parse(JSON.stringify(captureReplay(replica,prefix)));
  // Oracle: the live host's exact score, frame count and terminal WR1
  // snapshot at every bay, independently replayed in a second guest.
  const split={stage:i+1,lap:0,level:0,practice:false,finished:true,
    score:replica.score-replica.startScore,frames:replica.frame};
  const result=verifyReplay(guest,file,split);
  assert.equal(result.score,replica.score);
  assert.equal(result.status,replica.status);
  assert.throws(()=>verifyReplay(guest,file,{...split,score:split.score+1}),/does not match/);
  if(i<2) {
    prefix=continueReplay(file,first.upgrades[i]);
    upgradeSurf(replica,first.upgrades[i]);
  }
}
assert.deepEqual([replica.status,replica.total,replica.score],["won",9,first.score]);
const cursor=replayCursor(guest,file);
while(cursor.step())assert.equal(cursor.frames<=cursor.total,true);
assert.deepEqual(cursor.s.boat,replica.boat);
const row={stage:0,level:0,lap:0,practice:false,finished:true,score:first.score,frames:cursor.total};
assert.equal(verifyReplay(guest,file,row).status,"won");
for(const invalid of [{practice:true},{score:first.score+1},{frames:1},{lap:1},{level:1}])
  assert.throws(()=>verifyReplay(guest,file,{...row,...invalid}),/does not match/);
for(const invalid of [{build:"0".repeat(64)},{rules:"future"},{end:file.end+"!"},{score:9000},
  {bays:file.bays.slice(1)},{bays:Array(13).fill(file.bays[0])}])
  assert.throws(()=>verifyReplay(guest,{...file,...invalid}));
for(const controls of ["2?", "3241"+file.bays[0].controls.at(-1),file.bays[0].controls+"?", "1"+file.bays[0].controls.at(-1)]) {
  const invalid=structuredClone(file);
  invalid.bays[0].controls=controls;
  assert.throws(()=>verifyReplay(guest,invalid));
}
console.log("Surf verified full run and three splits",cursor.total,"frames",Buffer.byteLength(JSON.stringify(file)),"bytes");
console.log("Surf pilot",frames,"ticks,",Math.round(frames*1000/(performance.now()-start)),
  "ticks/s including planning and assertions, guest memory",startPages,"to",pages(),"64 KiB pages");
await mkdir("../../fleet-output",{recursive:true});
await writeFile("../../fleet-output/surf-route.json",JSON.stringify(first));
await writeFile("../../fleet-output/surf-proof.json",JSON.stringify({file,row}));
