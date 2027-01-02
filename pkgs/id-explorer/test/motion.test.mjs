import {test} from "node:test";
import assert from "node:assert/strict";
import {planMotion} from "../player/club/motion.mjs";
import {draw as playhouse} from "../player/club/playhouse.mjs";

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

test("playhouse: four-seat boards distinguish drops, flips and captures",()=>{
  const board=(bottomLeft,bottomRight)=>{
    const lines=["D to play","",...Array(6).fill(" . ".repeat(7)),
      " "+bottomLeft+"  "+bottomRight+" "+" . ".repeat(5)];
    const canvas={midwayFigures:[]};
    const c=new Proxy({canvas,createLinearGradient:()=>({addColorStop(){}})},
      {get:(obj,key)=>obj[key] ?? (()=>{})});
    assert.deepEqual(playhouse(c,"quarry-four",lines),[2,8]);
    assert.equal(canvas.midwayFigures.length,49);
    return frame(lines.join("\n"),...canvas.midwayFigures);
  };
  const end=board(".","D");
  const [drop]=planMotion("quarry-four",board(".","."),end);
  assert.equal(drop.type,"drop");
  assert.equal(drop.from.x,drop.to.x);
  assert.ok(drop.from.y<drop.to.y);
  assert.equal(planMotion("compass-flip",board(".","B"),end)[0].type,"turn");
  assert.ok(planMotion("citadel-race",board("D","B"),end).some(e=>e.type==="slide" && e.from.x===129));
});

test("playhouse: an auction handoff cannot replay a formerly exposed bid",()=>{
  const visible=frame("P1",piece("card","K",240,205,true));
  const hidden=frame("Pass to P2",piece("card","??",240,212));
  assert.deepEqual(planMotion("harbor-auction",visible,hidden),[]);
  assert.equal(planMotion("harbor-auction",hidden,visible).at(-1).type,"flip");
});

test("playhouse: a hooked throw follows Roc's trace once",()=>{
  const trace=[piece("track","!",72,22),piece("track","+",51,51),piece("track","+",30,80)];
  const aim=frame("aim",...trace,piece("pin","O"));
  const shot=frame("shot",piece("pin","."));
  assert.equal(planMotion("lantern-lanes",frame("setup"),aim)[0].type,"guide");
  const roll=planMotion("lantern-lanes",aim,shot).find(e=>e.type==="bowl");
  assert.deepEqual(roll.route,[...trace].reverse());
  assert.deepEqual(planMotion("lantern-lanes",aim,frame("spin",...trace)),[]);
});


test("current guest throw counters animate repeated faces but not unrelated rows",()=>{
  const dice=[piece("die",4),piece("die",2,24),piece("hold",true,24,42)];
  const cases=[
    ["pig-picnic","PIG PICNIC\nRounds: P1 0 - 0 P2   Rolls: 2/36 (Total 2)","PIG PICNIC\nRounds: P1 0 - 0 P2   Rolls: 3/36 (Total 3)"],
    ["fleet-five","| Fleet Five                   |\n| Voy 1/3 Sloop     Roll 1/3  Wind:Calm |","| Fleet Five                   |\n| Voy 1/3 Sloop     Roll 2/3  Wind:Calm |"],
    ["shutter-nine","| Dice [3] [4]  Tgt 7 | 2-die | Rem 45 | Moves 3 | T:1 |","| Dice [3] [4]  Tgt 7 | 2-die | Rem 42 | Moves 3 | T:2 |"],
    ["summit-dice","SUMMIT DICE Lv1   Score 0   Pitch 1/10   Alt 100m","SUMMIT DICE Lv1   Score 12   Pitch 2/10   Alt 200m"],
  ];
  for(const [id,before,after] of cases){
    assert.deepEqual(planMotion(id,frame(before,...dice),frame(after,...dice)).map(e=>[e.type,e.to.x]),[["roll",12]],id);
    assert.deepEqual(planMotion(id,frame(after,...dice),frame(after+"\nHint or score changed",...dice)),[],id);
    assert.deepEqual(planMotion(id,frame("Unknown old row",...dice),frame("Different unknown row",...dice)),[],id);
  }
});
