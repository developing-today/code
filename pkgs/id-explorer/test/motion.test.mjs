import {test} from "node:test";
import assert from "node:assert/strict";
import {planMotion} from "../player/club/motion.mjs";

const frame=(view,...items)=>({view,items});
const piece=(kind,value,x=12,y=12,selected=false)=>({kind,value,x,y,w:22,h:22,selected});

test("oracle: initial and repeated views never animate or consume a turn",()=>{
  const a=frame("A",piece("actor","bee"));
  assert.deepEqual(planMotion("honey-run",null,a),[]);
  assert.deepEqual(planMotion("honey-run",a,a),[]);
});

test("oracle: actor paths match identities even after crossing in opposite directions",()=>{
  for (let distance=1;distance<=120;distance++) {
    const a=frame("A",piece("actor","A",0),piece("actor","B",distance));
    const b=frame("B",piece("actor","B",0),piece("actor","A",distance));
    const events=planMotion("pinwheel-pier",a,b);
    assert.equal(events.length,2);
    for (const {from,to,type} of events) {
      assert.equal(type,distance>110?"burst":"move");
      if (type==="move") {
        assert.equal(from.value,to.value);
        assert.equal(Math.abs(from.x-to.x),distance);
      }
    }
  }
});

test("oracle: keep identical rerolled faces in motion, leave held dice still",()=>{
  const dice=[piece("die",4),piece("die",2,24),piece("hold",true,24,42)];
  const events=planMotion("fleet-five",frame("Ship\nRoll 1",...dice),frame("Ship\nRoll 2",...dice));
  assert.deepEqual(events.map(e=>[e.type,e.to.x]),[["roll",12]]);
});

test("oracle: the reveal animation never copies the previous player's face",()=>{
  const events=planMotion("pairs-parlor",frame("A",piece("card","7H")),frame("B",piece("card","##")));
  assert.equal(events.length,1);
  assert.equal(events[0].type,"flip");
  assert.equal(events[0].from.value,"##");
});

test("oracle: map redraw work is bounded and preserves the selected tile",()=>{
  const items=n=>Array.from({length:117},(_,i)=>piece("flow",n,i%13,Math.floor(i/13),n===1 && i===116));
  const events=planMotion("delta-works",frame("A",...items(0)),frame("B",...items(1)));
  assert.equal(events.length,16);
  assert.equal(events[0].type,"focus");
  assert.ok(events.every(({ms})=>ms>0 && ms<500));
});
