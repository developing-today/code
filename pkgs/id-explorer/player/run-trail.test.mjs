import test from "node:test";
import assert from "node:assert/strict";
import {actionFor,createTrail,geometry,boardFor,mountTrail} from "./run-trail.mjs";

const state={arena_w:3000,arena_h:2000,px:117,py:294,score:72,multiplier:2,kills:4,
  chasers:[[0,1],[44,13]],gates:[[230,77,370,77]],initial:{walls:"safe",alias:"PRIVATE"},
  skin_patch:"PRIVATE",notes:["PRIVATE"]};
const read=()=>({state,seat:1,paused:false});
const memory=()=>{
  const m=new Map();
  return {getItem:k=>m.get(k),setItem:(k,v)=>m.set(k,v),removeItem:k=>m.delete(k)};
};

test("Lifecycle oracle • no reads until consent, deliberate Step and timed tick are distinct",()=>{
  let now=40,reads=0;
  const r=createTrail("pacifism",()=>now);
  const get=()=>{reads++;return read()};
  r.accept("PRIVATE");
  r.append("input",get);
  assert.equal(reads,0);
  r.begin();
  r.append("start",get);
  r.accept('{"cap":"steer","dx":-30,"dy":6,"extra":"PRIVATE"}');
  r.append("input",get);
  now+=40;
  r.append("tick",get,40);
  r.append("pause",get);
  r.append("nextTick",()=>({...read(),paused:true}),40);
  r.append("resume",get);
  r.accept("restart");
  r.append("input",get);
  assert.deepEqual(r.frames.map(f=>f.kind),["start","input","tick","pause","nextTick","resume","restart"]);
  assert.equal(r.frames[4].paused,true);
  assert.equal(r.frames[4].interval,40);
  assert.equal(r.frames[2].at,40);
  assert.deepEqual(r.frames[1].inputs,["Steer -30,6"]);
  assert.deepEqual(r.frames[1].board.chasers,[[0,1],[44,13]]);
  assert.equal(r.frames[1].board.initial.walls,"safe");
  assert.ok(!JSON.stringify(r.frames).includes("PRIVATE"));
  r.stop("Stopped");
  r.append("tick",get);
  assert.equal(reads,6);
  r.clear();
  assert.deepEqual(r.frames,[]);
});

test("Privacy oracle • only finite geometry and per-game controls cross into playback",()=>{
  assert.equal(mountTrail({id:"chip8"}),undefined);
  for(const token of ["PRIVATE","w PRIVATE","constructor","__proto__","a\n","{\"cap\":\"steer\",\"dx\":999,\"dy\":4}"])
    assert.equal(actionFor("pacifism",token),"Action");
  assert.equal(actionFor("chess","w"),"Action");
  assert.equal(actionFor("asteroids","w"),"Thrust");
  assert.equal(actionFor("bricks",'{"type":"pointer","x":6,"y":11,"extra":"PRIVATE"}'),"Court 6,11");
  assert.equal(geometry("chess",state,"PRIVATE"),null);
  const rocks=[[19,45,3,2,1,"PRIVATE"],[21,11,"PRIVATE",0,1],[4,5,0,0,-1]];
  const s=geometry("asteroids",{...state,asteroids:rocks,shots:[[1,2,3,4,5]],angle:Infinity});
  rocks[0][0]=999;
  assert.deepEqual(s.asteroids,[[19,45,3,2,1]]);
  assert.deepEqual(s.shots,[[1,2,3,4]]);
  assert.equal(s.angle,0);
  assert.ok(!JSON.stringify(s).includes("PRIVATE"));
});

test("Cell oracle • court positions round-trip through public numeric indices, excluding text",()=>{
  const rows=Array(21).fill(" ".repeat(40));
  rows[0]="PRIVATE";rows[3]="    ====";rows[12]="   o";rows[20]="        -----";
  const board=geometry("bricks",state,JSON.stringify({rows}));
  assert.equal(board.wall[1],1);
  assert.equal(board.wall.reduce((a,b)=>a+b),1);
  assert.equal(board.ball[11],3);
  assert.equal(board.bat,8);
  assert.deepEqual(geometry("bricks",state,boardFor("bricks",board)),board);
  rows[7]=" #";rows[11]=" ".repeat(38)+"#";rows[18]="  O";
  const paddle=geometry("paddle-ball",state,rows.join("\n"));
  assert.deepEqual(paddle.bats,[6,10]);
  assert.equal(paddle.ball[17],2);
  assert.deepEqual(geometry("paddle-ball",state,boardFor("paddle-ball",paddle)),paddle);
  assert.ok(!JSON.stringify([paddle,board]).includes("PRIVATE"));
});

test("Restart oracle • handoff is one-use, expiring, scope-separated and remains passive",()=>{
  const a=createTrail("pacifism"),b=createTrail("pacifism"),s=memory();
  a.begin();a.append("start",read);a.append("restart",read);
  a.handoff(s,"one",1000);
  b.consume(s,"two",1010);
  assert.equal(b.frames.length,0);
  b.consume(s,"one",1010);
  assert.equal(s.getItem("one"),undefined);
  assert.deepEqual(a.frames,b.frames);
  assert.equal(b.recording,false);
  b.clear();
  a.handoff(s,"one",1000);
  b.consume(s,"one",92000);
  assert.equal(b.frames.length,0);
  s.setItem("one","{");b.consume(s,"one",90000);
  assert.equal(b.frames.length,0);
});

test("Bound oracle • malformed frames and capacity never interrupt game execution",()=>{
  const r=createTrail("bricks");
  r.begin();
  assert.doesNotThrow(()=>r.append("tick",()=>{throw Error("corrupt game")}));
  assert.equal(r.recording,false);
  assert.match(r.reason,/partial/);
  r.begin();
  for(let i=0;i<5000;i++)r.append("tick",()=>({seat:1}),100);
  assert.equal(r.frames.length,4096);
  assert.equal(r.recording,false);
  assert.match(r.reason,/partial/);
});
