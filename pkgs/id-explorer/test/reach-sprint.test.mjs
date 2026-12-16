import assert from "node:assert/strict";
import {test} from "node:test";
import {defineLane} from "../live/lanes.mjs";
import {sprint,ghost,sprintTarget,steerTo,pilot,nextGate,advancePilot} from "../reach/sprint.mjs";
import {maskOf,sector} from "../reach/protocol.mjs";
import {gossip} from "../reach/mesh.mjs";

test("oracle: mixed frame sizes and lost time leave identical applied controls and final positions",()=>{
  let rng=0x91a1;
  const draw=max=>((rng=(Math.imul(rng,1664525)+1013904223)>>>0)>>>6)%max;
  for(let trial=0;trial<64;trial++) {
    const start=draw(4096), run=sprint.start(start,0), single=sprint.open(start);
    let elapsed=0;
    for(let i=0;i<90;i++) {
      elapsed+=i===37?1512:draw(83);
      const cmd=i%2?draw(5):steerTo(draw(64),draw(64));
      const n=run.advance(elapsed,cmd);
      assert.ok(n<=48);
      for(let j=0;j<n;j++) single.step(cmd,1);
      assert.equal(run.lane.tick+run.clock.dropped,Math.floor(elapsed*240/1000));
      assert.equal(sector(run.lane.state.x,run.lane.state.y),start);
    }
    const file=run.lane.receipt();
    assert.deepEqual(single.receipt(),file);
    assert.deepEqual(sprint.verify(JSON.parse(JSON.stringify(file))).state,run.lane.state);
    const replay=ghost(file,start);
    assert.deepEqual(replay(file.tick+1),single.state);
    assert.equal(ghost(file,start^1),null);
  }
});

test("oracle: a serpentine course hits each beacon and stops within its terminal batch",()=>{
  const run=sprint.open(4095);
  let mask=0, count=0;
  for(let row=0;row<4;row++) for(let i=0;i<4;i++) {
    const x=8+16*(row%2?3-i:i),y=8+16*row;
    mask|=maskOf(x,y);
    for(let n=0;run.state.mask!==mask && n<5;n++) run.step(steerTo(x,y),100);
    assert.equal(run.state.mask,mask);
    count++;
    assert.equal(run.finished(),count===16);
  }
  assert.ok(run.tick<14400 && run.tick%100!==0);
  assert.equal(run.step(1,100),0);
  assert.deepEqual(sprint.verify(run.receipt()).state,run.state);
  assert.equal(nextGate(run.state,0),undefined);
  const state=pilot(4,8);
  assert.deepEqual(nextGate(state,0),{x:8,y:8});
  assert.notDeepEqual(nextGate(state,1),{x:8,y:8});
  assert.deepEqual(nextGate(state,65535),{x:8,y:8});
  assert.throws(()=>advancePilot(state,4101,1));
  assert.throws(()=>advancePilot(state,0,101));
});

test("oracle: an idle minute ends at exactly 14,400 ticks, with bounded canonical runs",()=>{
  const run=sprint.open(20);
  for(let i=0;i<200;i++) run.step(0,100);
  const f=run.receipt();
  assert.equal(f.tick,14400);
  assert.deepEqual(f.runs,[0,14400]);
  assert.ok(sprint.verify(f).finished());
  for(const forged of [
    {id:"another"}, {seed:21}, {seed:-1}, {seed:4096}, {tick:0}, {tick:14401}, {runs:[]},
    {runs:[0,14399]}, {runs:[0,14401]}, {runs:[0,1,0,14399]}, {runs:[null,14400]},
    {runs:[1,14400]}, {runs:[0,2**36]}, {runs:[0,.1]}, {runs:[0,-2]}, {runs:[0]},
    {result:[...f.result,0]}, {source:"observations"}, {url:"https://example.org/"},
  ]) assert.throws(()=>sprint.verify({...f,...forged}));
});

test("oracle: an impure sampling host can replay its recorded observations without reading the sensor again",()=>{
  // Example non-game use. Only the integral of the supplied data is checkable.
  const meter=defineLane({
    id:"meter.1",hz:1000,limit:255,duration:5000,source:"observations",
    init:()=>({sum:0}),apply:(p,value,n)=>{p.sum+=value*n;},read:p=>p.sum,
  });
  const a=meter.start(0,0,100);
  let reads=0;
  const sensor=()=>++reads*10;
  for(let i=1;i<=25;i++) a.advance(20*i,sensor());
  assert.equal(meter.source,"observations");
  const f=a.lane.receipt();
  assert.equal(meter.verify(f).state.sum,20*10*25*26/2);
  assert.equal(reads,25);
  assert.throws(()=>sprint.verify(f));
  assert.throws(()=>a.lane.step(256,1));
  assert.throws(()=>defineLane({id:"untrusted",hz:50,duration:200,limit:1,source:"claim"}));
});

test("oracle: invalid gossip tails cannot publish, forward or poison earlier frames",()=>{
  const seen=[], router=gossip(data=>seen.push(data)), a=router.join(), b=router.join();
  const lamp={t:"lights",z:42,mask:4};
  const boat={t:"pose",id:"1".repeat(16),h:0,x:8,y:8,c:1,seq:15};
  assert.equal(router.receive(a,[[0,lamp],[1,boat],[0,{t:"ask",z:4096}]]),false);
  assert.deepEqual(seen,[]);
  assert.deepEqual(b.drain(),[]);
  assert.deepEqual(router.join().drain(),[]);
  assert.ok(router.receive(a,[[0,lamp],[1,boat]]));
  assert.deepEqual(seen,[lamp,boat]);
  assert.equal(b.drain().length,2);
});

test("oracle: a sea tap is clamped to the near edge on both sides of each world seam",()=>{
  for(let z=0;z<4096;z++) {
    const p=sprint.open(z).state;
    const wrap=v=>(v+4096)%4096;
    assert.deepEqual(sprintTarget(p,wrap(p.x0-1),wrap(p.y0+64)),{x:p.x0,y:p.y0+63});
    assert.deepEqual(sprintTarget(p,wrap(p.x0+64),wrap(p.y0-1)),{x:p.x0+63,y:p.y0});
  }
});
