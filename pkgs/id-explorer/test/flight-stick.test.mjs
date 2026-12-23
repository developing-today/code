import assert from "node:assert/strict";
import test from "node:test";
import {stickCommand} from "../player/club/flight.mjs";

test("heading oracle • every bearing converges by the short arc and thrust waits for alignment",()=>{
  for(let initial=0;initial<16;initial++) for(let target=0;target<16;target++){
    const x=Math.cos(target*Math.PI/8), y=Math.sin(target*Math.PI/8);
    let angle=initial;
    const distance=Math.min(Math.abs(target-angle),16-Math.abs(target-angle));
    for(let i=0;i<distance;i++){
      const keys=stickCommand(x,y,angle);
      assert.equal(keys.includes("w"),distance-i===1);
      angle=(angle+(keys[0]==="a"?15:1))%16;
    }
    assert.equal(angle,target);
    assert.deepEqual(stickCommand(x,y,angle),["w"]);
    assert.deepEqual(stickCommand(.5*x,.5*y,angle),[]);
    assert.deepEqual(stickCommand(.03*x,.03*y,initial),[]);
  }
});

import {steerVector} from "../player/hold.mjs";

test("intermediate throws burn less often, with the same guest inputs",()=>{
  const count=x=>Array.from({length:12},(_,tick)=>stickCommand(x,0,0,tick).includes("w")).filter(Boolean).length;
  assert.deepEqual([.5,.62,.75,.92].map(count),[0,3,6,12]);
});
test("Pacifism vertical controls compensate for the quarter-turn",()=>{
  for(const [x,y] of [[1,0],[0,-1],[-1,0],[0,1],[.75,-.8]]) {
    assert.deepEqual(steerVector(x,y,true),steerVector(-y,x));
  }
});
