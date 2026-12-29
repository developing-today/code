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

import {rockPoint} from "../player/club/retro.mjs";

test("field aiming inverts both portrait rotation and letterboxing, excluding score bar and margins",()=>{
  for (const portrait of [true,false]) {
    for (const [width,height] of [[360,660],[932,400],[1140,740]]) {
      const rect={left:56,top:72,width,height};
      const w=portrait?260:480,h=portrait?500:288;
      const k=Math.min(width/w,height/h);
      const aim=(x,y)=>rockPoint(rect,rect.left+width/2+(x-w/2)*k,rect.top+height/2+(y-h/2)*k,portrait);
      assert.equal(aim(w/2,9),undefined);
      assert.equal(aim(-4,h/2),undefined);
      for (const [u,v] of [[.1,.24],[.75,.9],[.5,.5]]) {
        const p=portrait?aim(10+240*v,30+460*(1-u)):aim(10+460*u,36+240*v);
        assert.ok(Math.abs(p.u-u)<1e-6 && Math.abs(p.v-v)<1e-6);
      }
    }
  }
});
